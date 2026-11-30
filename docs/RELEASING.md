# Build and release

The application version comes from `Cargo.toml`. The Debian changelog adds a
package revision. The Rust build keeps the `rooz` package and executable names
and uses revision `0.4.2-2` so it upgrades the published `0.4.2-1` package.

On the target distribution, install Rust 1.85 or later and build as an ordinary
user.

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libfontconfig-dev libsqlite3-dev python3 dpkg-dev
./scripts/build-deb.sh
python3 scripts/source-archive.py
(cd dist && sha256sum -c SHA256SUMS)
```

The build runs Cargo tests and the same calendar validator included with the
app. It writes `dist/roozlet_0.4.2-2_<architecture>.deb` with library dependencies
from `dpkg-shlibdeps`. Build on a distribution with libraries at least as old as
the deployment target. The GitHub Actions build uses Ubuntu 24.04 for the
Linux Mint 22 baseline. The package uses the build architecture because it
contains an ELF executable. It includes GTK desktop integration, the calendar
datasets, fonts, seasonal artwork, and dependency notices. Installing it
preserves existing XDG files and leaves startup under user control.

Cargo uses `Cargo.lock` and fetches crates if the build cache is empty. Once the
cache is populated, set `CARGO_NET_OFFLINE=true` for offline builds. The package
and source archive normalize file times using `SOURCE_DATE_EPOCH` or the current
Debian changelog timestamp. Compare reproducibility on the same compiler,
architecture and native library baseline.

Source archives require a Git checkout and include tracked regular files using
their current working-tree contents. Untracked files, symbolic links, databases
and original source PDFs are excluded.

Standard debhelper packaging also uses the native Cargo build and staging
script. Install the dependencies in `debian/control` and run
`dpkg-buildpackage -us -uc -b`.

## GitHub artifacts

CI runs Cargo formatting, Clippy, logic/data tests, an Xvfb GTK smoke test with a
private D-Bus session and a package build. The release-preparation workflow runs
for version tags and manual dispatch. It uploads build artifacts with read-only
repository permissions. Publish a new tag and attach the package, source archive
and `SHA256SUMS` only with owner authorization.

Original application code and documentation use Saeed Taheri's MIT license.
Dependency notices ship with the package. Retrieve the original University
of Tehran PDF from the provenance link for re-verification. Keep real user
settings, private databases, credentials and unrelated desktop captures out of
source bundles.
