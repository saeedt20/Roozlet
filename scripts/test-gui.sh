#!/bin/sh
set -eu
ROOZ_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOZ_ROOT"
ROOZ_TEST_HOME=$(mktemp -d)
trap 'rm -rf "$ROOZ_TEST_HOME"' EXIT
for scale in 1 2; do
    GDK_SCALE="$scale" XDG_CONFIG_HOME="$ROOZ_TEST_HOME/config-$scale" XDG_DATA_HOME="$ROOZ_TEST_HOME/data-$scale" \
        GIO_USE_VFS=local GTK_USE_PORTAL=0 NO_AT_BRIDGE=1 ROOZ_GUI_TESTS=1 GDK_CORE_DEVICE_EVENTS=1 \
        dbus-run-session -- cargo test --locked --lib app::tests::gtk_smoke -- --ignored --exact
done
