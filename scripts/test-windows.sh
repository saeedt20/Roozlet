#!/bin/sh
# Run the logic and data tests as Windows programs under Wine, after scripts/build-windows.sh.
set -eu
ROOZ_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOZ_ROOT"
ROOZ_TARGET=$(realpath "${CARGO_TARGET_DIR:-target}")
ROOZ_GTK=$ROOZ_TARGET/windows/gtk
# Wine 9 on Ubuntu 24.04 stops at once when TMPDIR is set.
unset TMPDIR
export WINEDEBUG=-all WINEPREFIX="$ROOZ_TARGET/windows/wine"
wineboot --init >/dev/null 2>&1
wineserver --wait
WINEPATH=$(winepath -w "$ROOZ_GTK/ucrt64/bin")
export WINEPATH
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR="$ROOZ_GTK" PKG_CONFIG_LIBDIR="$ROOZ_GTK/ucrt64/lib/pkgconfig"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine
cargo test --locked --target x86_64-pc-windows-gnu --target-dir "$ROOZ_TARGET"
