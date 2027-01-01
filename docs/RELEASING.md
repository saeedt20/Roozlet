# Build and release

The application version comes from `Cargo.toml`. The Debian changelog adds a
package revision. The Rust build keeps the `rooz` package and executable names
and uses version `0.7.0-1` so it upgrades earlier releases.

On the target distribution, install Rust 1.85 or later and build as an ordinary
user.

```sh
sudo apt install build-essential pkg-config libgtk-3-dev libfontconfig-dev libsqlite3-dev python3 dpkg-dev
./scripts/build-deb.sh
python3 scripts/source-archive.py
(cd dist && sha256sum -c SHA256SUMS)
```

The build runs Cargo tests and the same calendar validator included with the
app. It writes `dist/roozlet_0.7.0-1_<architecture>.deb` with library dependencies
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

## Windows installer

Build it on Ubuntu 24.04. MSYS2 packages are downloaded once and checked against
the checksums in `windows/packages.lock`.

```sh
sudo apt install gcc-mingw-w64-x86-64 nsis zstd libglib2.0-bin dpkg-dev
rustup target add x86_64-pc-windows-gnu
./scripts/build-windows.sh
```

The script writes `dist/roozlet-0.7.0-windows-setup.exe`. Run
`python3 scripts/source-archive.py` afterwards to include it in `SHA256SUMS`.
`./scripts/test-windows.sh` runs the logic and data tests under Wine. Wine is not
Windows: also install and start each release on a Windows 11 computer.

`python3 scripts/windows-packages.py --update` moves `windows/packages.lock` to
the current MSYS2 packages. MSYS2 removes old packages from its main folder in
time, so update the lock when a download is no longer available.

The installer is not code-signed.

## GitHub artifacts

CI runs Cargo formatting, Clippy, logic/data tests, an Xvfb GTK smoke test with a
private D-Bus session and a package build. The release-preparation workflow runs
for version tags and manual dispatch. It uploads build artifacts with read-only
repository permissions. The workflows do not build the Windows installer. Publish
a new tag and attach the package, Windows installer, source archive and
`SHA256SUMS` only with owner authorization.

Original application code and documentation use Saeed Taheri's MIT license.
Dependency notices ship with the package. Retrieve the original University
of Tehran PDF from the provenance link for re-verification. Keep real user
settings, private databases, credentials and unrelated desktop captures out of
source bundles.
