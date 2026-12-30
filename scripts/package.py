#!/usr/bin/python3
"""Stage Roozlet and build a native Debian package as an ordinary user."""

import argparse
import gzip
import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP_VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def copy_crate_licenses(dest, target=None):
    target = target or next(
        line.split()[1] for line in command("rustc", "-vV").splitlines() if line.startswith("host:")
    )
    metadata = json.loads(command(
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", target
    ))
    notices = []
    for package in sorted(metadata["packages"], key=lambda record: (record["name"], record["version"])):
        if package["source"] is None:
            continue
        name = f'{package["name"]}-{package["version"]}'
        notices.append(f'{name}: {package["license"] or "See accompanying license"}')
        folder = Path(package["manifest_path"]).parent
        files = [path for path in folder.iterdir() if path.is_file()
                 and path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))]
        if package["license_file"]:
            files.append(folder / package["license_file"])
        for path in set(files):
            target = dest / name / path.name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
    dest.mkdir(parents=True, exist_ok=True)
    (dest / "DEPENDENCIES").write_text("\n".join(notices) + "\n")


def stage(dest, binary):
    dest = Path(dest)
    dest.mkdir(parents=True, exist_ok=True)
    launcher = dest / "usr/bin/rooz"
    launcher.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(binary, launcher)
    launcher.chmod(0o755)
    resources = dest / "usr/share/rooz"
    for name in ["calendars", "fonts", "themes"]:
        shutil.copytree(ROOT / "data" / name, resources / name, dirs_exist_ok=True)
    for source, target in [
        ("data/rooz.desktop", "usr/share/applications/rooz.desktop"),
        ("data/icons/rooz.svg", "usr/share/icons/hicolor/scalable/apps/rooz.svg"),
        ("debian/copyright", "usr/share/doc/rooz/copyright"),
    ]:
        path = dest / target
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / source, path)
    doc = dest / "usr/share/doc/rooz"
    for name in ["README.md", "README.fa.md", "THIRD_PARTY_NOTICES.md", "LICENSE"]:
        shutil.copyfile(ROOT / name, doc / name)
    for name in ["DATA_SOURCES.md", "DESIGN.md", "TESTING.md", "RELEASING.md"]:
        shutil.copyfile(ROOT / "docs" / name, doc / name)
    copy_crate_licenses(doc / "rust-licenses")
    (doc / "changelog.Debian.gz").write_bytes(
        gzip.compress((ROOT / "debian/changelog").read_bytes(), mtime=0)
    )
    man = dest / "usr/share/man/man1/rooz.1.gz"
    man.parent.mkdir(parents=True, exist_ok=True)
    man.write_bytes(gzip.compress((ROOT / "data/rooz.1").read_bytes(), mtime=0))


def build(binary):
    version = command("dpkg-parsechangelog", "-S", "Version")
    if version.rsplit("-", 1)[0] != APP_VERSION:
        raise SystemExit("Cargo and Debian versions differ")
    metadata = (ROOT / "debian/control").read_text()
    maintainer = re.search(r"^Maintainer: (.+)$", metadata, re.MULTILINE).group(1)
    homepage = re.search(r"^Homepage: (.+)$", metadata, re.MULTILINE).group(1)
    arch = command("dpkg", "--print-architecture")
    library_deps = command("dpkg-shlibdeps", "-O", f"-e{binary}").removeprefix("shlibs:Depends=")
    depends = f"{library_deps}, tzdata"
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    artifact = dist / f"roozlet_{version}_{arch}.deb"
    epoch = int(os.environ.get("SOURCE_DATE_EPOCH", command("dpkg-parsechangelog", "-S", "Timestamp")))
    with tempfile.TemporaryDirectory(prefix="rooz-build-") as tmp:
        dest = Path(tmp)
        stage(dest, binary)
        control = dest / "DEBIAN"
        control.mkdir()
        size = sum(p.stat().st_size for p in dest.rglob("*") if p.is_file())
        (control / "control").write_text(
            f"Package: rooz\nVersion: {version}\nArchitecture: {arch}\nSection: utils\nPriority: optional\n"
            f"Maintainer: {maintainer}\nHomepage: {homepage}\nDepends: {depends}\n"
            f"Installed-Size: {(size + 1023) // 1024}\n"
            "Description: compact offline Persian calendar for Xfce\n"
            " Roozlet displays three calendars with bilingual settings and offline Iranian holidays.\n"
        )
        md5 = []
        for path in sorted(dest.rglob("*")):
            if path.is_file() and control not in path.parents:
                md5.append(f"{hashlib.md5(path.read_bytes()).hexdigest()}  {path.relative_to(dest)}")
        (control / "md5sums").write_text("\n".join(md5) + "\n")
        for path in dest.rglob("*"):
            os.utime(path, (epoch, epoch))
            path.chmod(0o755 if path.is_dir() or path == dest / "usr/bin/rooz" else 0o644)
        os.utime(dest, (epoch, epoch))
        dest.chmod(0o755)
        subprocess.run(
            ["dpkg-deb", "--root-owner-group", "--build", str(dest), str(artifact)],
            check=True,
            env={**os.environ, "SOURCE_DATE_EPOCH": str(epoch)},
        )
    (dist / "SHA256SUMS").write_text(f"{hashlib.sha256(artifact.read_bytes()).hexdigest()}  {artifact.name}\n")
    print(artifact)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--stage", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    stage(args.stage, binary) if args.stage else build(binary)
