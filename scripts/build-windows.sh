#!/bin/sh
# Build the Windows installer on Ubuntu. Needs gcc-mingw-w64-x86-64, nsis, zstd,
# libglib2.0-bin, dpkg-dev and `rustup target add x86_64-pc-windows-gnu`.
set -eu
ROOZ_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOZ_ROOT"
ROOZ_TARGET=${CARGO_TARGET_DIR:-target}
ROOZ_WINDOWS=$ROOZ_TARGET/windows
rm -rf "$ROOZ_WINDOWS/gtk"
python3 scripts/windows-packages.py --cache "$ROOZ_WINDOWS/packages" --target "$ROOZ_WINDOWS/gtk"
ROOZ_GTK=$(cd "$ROOZ_WINDOWS/gtk" && pwd)
ROOZ_RESOURCE=$(cd "$ROOZ_WINDOWS" && pwd)/rooz-resource.o
ROOZ_VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
(cd windows && x86_64-w64-mingw32-windres "-DROOZ_VERSION=\\\"$ROOZ_VERSION\\\"" \
    "-DROOZ_NUMBERS=$(echo "$ROOZ_VERSION" | tr . ,),0" rooz.rc "$ROOZ_RESOURCE")
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR="$ROOZ_GTK" PKG_CONFIG_LIBDIR="$ROOZ_GTK/ucrt64/lib/pkgconfig"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
cargo rustc --release --locked --target x86_64-pc-windows-gnu --target-dir "$ROOZ_TARGET" --bin rooz -- \
    -C "link-arg=$ROOZ_RESOURCE" -C link-arg=-Wl,--no-insert-timestamp
exec python3 scripts/package-windows.py --gtk "$ROOZ_GTK/ucrt64" \
    --binary "$ROOZ_TARGET/x86_64-pc-windows-gnu/release/rooz.exe" "$@"
