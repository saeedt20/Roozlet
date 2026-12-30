# Rooz development

Read docs/BUILD_SPEC.md and keep the default card compact. Source and installed
assets are independent of the working directory. No runtime network calls.

- Launch with `scripts/dev-run.sh --calendar`.
- Run logic tests with `cargo test --locked`.
- Run `scripts/test-gui.sh` on a graphical display.
- Validate data with `scripts/dev-run.sh --check-data`.
- Build the package with `scripts/build-deb.sh`.
- Build the Windows installer with `scripts/build-windows.sh`.

Keep the authoritative application version in Cargo.toml and match it in the
Debian changelog. Follow docs/DATA_SOURCES.md when updating annual data. Never
mark a user data package officially verified based on structural checks alone.

Do not copy real user settings, third-party desktop windows, secrets or logs into
this repository. Capture screenshots using exact Rooz window IDs. Publication
uses the owner's MIT license and attribution. Repository: saeedt20/Roozlet.
Do not publish new releases or send external messages without user authorization.
