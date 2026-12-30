#!/usr/bin/python3
"""Collect Roozlet and the GTK files it needs, and build the Windows installer."""

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from package import APP_VERSION, ROOT, copy_crate_licenses

TARGET = "x86_64-pc-windows-gnu"
# Part of Windows 10 and later. Anything else has to be in the installer.
SYSTEM = set("""
    advapi32 bcrypt bcryptprimitives comctl32 comdlg32 crypt32 d3d11 dnsapi dwmapi dwrite gdi32 gdiplus hid imm32
    iphlpapi kernel32 msimg32 msvcrt ntdll ole32 oleaut32 opengl32 rpcrt4 setupapi shell32 shlwapi user32 userenv
    usp10 uuid uxtheme version windowscodecs winmm winspool.drv ws2_32
""".split())
LOADERS = Path("lib/gdk-pixbuf-2.0/2.10.0/loaders")


def libraries(folder, programs):
    """Every library in the folder that the programs load, directly or through another library."""
    queue, found = list(programs), set()
    while queue:
        listing = subprocess.check_output(["x86_64-w64-mingw32-objdump", "-p", queue.pop()], text=True)
        for name in re.findall(r"DLL Name: (\S+)", listing):
            path = folder / name
            system = name.lower().removesuffix(".dll")
            if not path.is_file() and system not in SYSTEM and not system.startswith("api-ms-win-"):
                raise SystemExit(f"Missing library: {name}")
            if path.is_file() and path not in found:
                found.add(path)
                queue.append(path)
    return sorted(found)


def copy(source, target):
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)


def stage(dest, binary, gtk):
    copy(binary, dest / "bin/rooz.exe")
    loaders = [LOADERS / name for name in re.findall(r"loaders\\\\(\S+\.dll)", (ROOT / "windows/loaders.cache").read_text())]
    for loader in loaders:
        copy(gtk / loader, dest / loader)
    copy(ROOT / "windows/loaders.cache", dest / LOADERS.parent / "loaders.cache")
    for library in libraries(gtk / "bin", [binary, *(gtk / loader for loader in loaders)]):
        copy(library, dest / "bin" / library.name)

    schemas = dest / "share/glib-2.0/schemas"
    schemas.mkdir(parents=True)
    subprocess.run(["glib-compile-schemas", f"--targetdir={schemas}", gtk / "share/glib-2.0/schemas"], check=True)
    icons = dest / "share/icons"
    shutil.copytree(gtk / "share/icons/Adwaita/symbolic", icons / "Adwaita/symbolic")
    used = set(re.findall(r'"([a-z-]+-symbolic)"', "".join(p.read_text() for p in (ROOT / "src").rglob("*.rs"))))
    missing = used - {path.stem for path in icons.rglob("*.svg")}
    if missing:
        raise SystemExit(f"Missing icons: {sorted(missing)}")
    copy(gtk / "share/icons/Adwaita/index.theme", icons / "Adwaita/index.theme")
    copy(gtk / "share/icons/hicolor/index.theme", icons / "hicolor/index.theme")
    copy(ROOT / "data/icons/rooz.svg", icons / "hicolor/scalable/apps/rooz.svg")
    for name in ["glib20.mo", "gtk30.mo"]:
        copy(gtk / "share/locale/fa/LC_MESSAGES" / name, dest / "share/locale/fa/LC_MESSAGES" / name)
    copy(ROOT / "windows/settings.ini", dest / "etc/gtk-3.0/settings.ini")

    for name in ["calendars", "fonts", "themes"]:
        shutil.copytree(ROOT / "data" / name, dest / "share/rooz" / name)
    copy(ROOT / "windows/fonts.conf", dest / "share/rooz/fonts/windows.conf")

    copy(ROOT / "LICENSE", dest / "LICENSE.txt")
    licenses = dest / "licenses"
    copy(ROOT / "THIRD_PARTY_NOTICES.md", licenses / "THIRD_PARTY_NOTICES.md")
    copy(ROOT / "windows/packages.lock", licenses / "windows-packages.txt")
    shutil.copytree(gtk / "share/licenses", licenses / "libraries")
    copy_crate_licenses(licenses / "rust", TARGET)


def installer(dest, output):
    size = sum(path.stat().st_size for path in dest.rglob("*") if path.is_file()) // 1024
    subprocess.run(
        ["makensis", "-V2", "-WX", f"-DVERSION={APP_VERSION}", f"-DSTAGE={dest}", f"-DOUTPUT={output}",
         f"-DSIZE={size}", ROOT / "windows/roozlet.nsi"],
        check=True,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--gtk", required=True, type=Path)
    parser.add_argument("--stage", type=Path, help="keep the collected files here")
    args = parser.parse_args()
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    output = dist / f"roozlet-{APP_VERSION}-windows-setup.exe"
    epoch = int(os.environ.get("SOURCE_DATE_EPOCH") or subprocess.check_output(
        ["dpkg-parsechangelog", "-S", "Timestamp"], cwd=ROOT, text=True))
    with tempfile.TemporaryDirectory(prefix="rooz-windows-") as temporary:
        dest = args.stage.resolve() if args.stage else Path(temporary) / "Roozlet"
        if dest.exists():
            raise SystemExit(f"{dest} already exists")
        stage(dest, args.binary.resolve(strict=True), args.gtk.resolve(strict=True))
        for path in dest.rglob("*"):
            os.utime(path, (epoch, epoch))
        installer(dest, output)
    print(f"{hashlib.sha256(output.read_bytes()).hexdigest()}  {output.name}")
