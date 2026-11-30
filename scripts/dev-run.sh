#!/bin/sh
set -eu
ROOZ_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOZ_ROOT"
ROOZ_TARGET=${CARGO_TARGET_DIR:-target}
cargo build --quiet --locked --target-dir "$ROOZ_TARGET"
exec "$ROOZ_TARGET/debug/rooz" "$@"
