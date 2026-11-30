#!/bin/sh
set -eu
ROOZ_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOZ_ROOT"
ROOZ_TARGET=${CARGO_TARGET_DIR:-target}
cargo test --locked --target-dir "$ROOZ_TARGET"
cargo build --release --locked --target-dir "$ROOZ_TARGET"
"$ROOZ_TARGET/release/rooz" --check-data
exec python3 scripts/package.py --binary "$ROOZ_TARGET/release/rooz"
