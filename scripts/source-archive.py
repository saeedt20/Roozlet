#!/usr/bin/python3
"""Create a deterministic publication-review source bundle, without private files."""

import gzip, hashlib, io, os, subprocess, tarfile, tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]

DIST = ROOT / "dist"
DIST.mkdir(exist_ok=True)
target = DIST / f"roozlet-{VERSION}-source.tar.gz"
def debian_field(field):
    return subprocess.check_output(["dpkg-parsechangelog", "-S", field], cwd=ROOT, text=True).strip()


epoch = int(os.environ.get("SOURCE_DATE_EPOCH", debian_field("Timestamp")))
EXCLUDED = {".git", "dist", "build", "target", "__pycache__", ".ruff_cache", ".pytest_cache"}
tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode().split("\0")
with (
    target.open("wb") as out,
    gzip.GzipFile(filename="", mode="wb", fileobj=out, mtime=epoch) as compressed,
    tarfile.open(fileobj=compressed, mode="w") as archive,
):
    for name in sorted(filter(None, tracked)):
        rel = Path(name)
        p = ROOT / rel
        if (
            not p.is_file()
            or p.is_symlink()
            or any(part in EXCLUDED or part.startswith(".venv") for part in rel.parts)
            or p.suffix.lower() in (".pdf", ".pyc", ".deb", ".db", ".sqlite", ".sqlite3")
            or any(p.name.endswith(ext + tail) for ext in (".db", ".sqlite", ".sqlite3")
                   for tail in ("-wal", "-shm", "-journal"))
            or rel.parts[:2] == ("debian", "rooz")
        ):
            continue
        entry = tarfile.TarInfo(f"roozlet-{VERSION}/{rel}")
        data = p.read_bytes()
        entry.size = len(data)
        entry.mtime = epoch
        entry.mode = 0o755 if os.access(p, os.X_OK) else 0o644
        entry.uid = entry.gid = 0
        archive.addfile(entry, io.BytesIO(data))
version = debian_field("Version")
installers = DIST.glob(f"roozlet-{VERSION}-windows-setup.exe")
assets = sorted([target, *DIST.glob(f"roozlet_{version}_*.deb"), *installers])
(DIST / "SHA256SUMS").write_text(
    "".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in assets)
)
print(target)
