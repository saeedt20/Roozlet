#!/usr/bin/python3
"""Download the pinned GTK libraries for Windows, or pin the current versions with --update."""

import argparse
import concurrent.futures
import hashlib
import io
import re
import subprocess
import tarfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / "windows/packages.lock"
SITE = "https://repo.msys2.org/mingw/ucrt64/"
PREFIX = "mingw-w64-ucrt-x86_64-"
WANTED = ["gtk3", "fontconfig", "sqlite3"]
# For the command line tools of SQLite. The app does not use them.
UNUSED = {"tcl", "readline", "wineditline", "tzdata"}


def read(url):
    with urllib.request.urlopen(url, timeout=120) as response:
        return response.read()


def update():
    index = subprocess.run(["zstd", "-dc"], input=read(SITE + "ucrt64.db"), capture_output=True, check=True).stdout
    packages, provided = {}, {}
    with tarfile.open(fileobj=io.BytesIO(index)) as archive:
        for entry in archive:
            if not entry.name.endswith("/desc"):
                continue
            blocks = archive.extractfile(entry).read().decode().strip().split("\n\n")
            record = {lines[0].strip("%"): lines[1:] for lines in (block.splitlines() for block in blocks)}
            name = record["NAME"][0]
            packages[name] = record
            for other in record.get("PROVIDES", []):
                provided.setdefault(re.split("[<>=]", other)[0], name)
    queue, chosen = [PREFIX + name for name in WANTED], {}
    while queue:
        name = re.split("[<>=]", queue.pop())[0]
        name = name if name in packages else provided[name]
        if name in chosen or name.removeprefix(PREFIX) in UNUSED:
            continue
        chosen[name] = packages[name]
        queue += packages[name].get("DEPENDS", [])
    LOCK.write_text("".join(
        f'{chosen[name]["SHA256SUM"][0]}  {chosen[name]["FILENAME"][0]}\n' for name in sorted(chosen)
    ))


def fetch(line, cache):
    checksum, name = line.split()
    path = cache / name
    if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != checksum:
        content = read(SITE + name)
        if hashlib.sha256(content).hexdigest() != checksum:
            raise SystemExit(f"Checksum differs: {name}")
        path.write_bytes(content)
    return path


def unpack(cache, target):
    """Download every pinned package and unpack it into an empty folder."""
    cache.mkdir(parents=True, exist_ok=True)
    target.mkdir(parents=True)
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        paths = list(pool.map(lambda line: fetch(line, cache), LOCK.read_text().splitlines()))
    for path in paths:
        subprocess.run(["tar", "--zstd", "--anchored", "--exclude=.[A-Z]*", "-xf", path, "-C", target], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--update", action="store_true")
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--target", type=Path)
    args = parser.parse_args()
    if args.update:
        update()
    else:
        unpack(args.cache, args.target)
