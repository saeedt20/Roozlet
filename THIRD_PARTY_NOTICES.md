# Third-party materials

* **Vazirmatn 33.003** — Saber Rastikerdar, SIL OFL 1.1. Regular, Medium and
  SemiBold static TTFs are unmodified standard Latin/Persian fonts. Font license:
  `data/fonts/vazirmatn/OFL.txt`. https://github.com/rastikerdar/vazirmatn/tree/v33.003.
* **Iranian calendar facts** — University of Tehran Calendar Center, final 1405
  annual calendar and official 1350–1450 leap-year markings. Rooz distributes normalized date/occasion facts and its own
  concise translations, not a copy of the PDF or a license to the website.
  Exact source, revision, checksum, extraction repairs and coverage are recorded
  in `docs/DATA_SOURCES.md` and the annual JSON. No community event repository
  was incorporated; it was inspected and rejected because it conflated Fridays
  with statutory holidays and omitted coincident religious occasions.
* On Linux, GTK 3, Cairo, Pango, Fontconfig, SQLite and timezone data are shared
  system dependencies. The Windows installer brings its own libraries, listed below.
* Rust crates and their versions are recorded in `Cargo.lock`. The Debian
  package includes their license notices in `/usr/share/doc/rooz/rust-licenses/`.
  `chrono-tz` supplies the IANA rules for Asia/Tehran; Roozlet uses the local
  system zone when that option is selected.

Original application code and documentation are MIT licensed, copyright
2026 Saeed Taheri; see `LICENSE`. The materials above retain their own licenses
and attribution; the MIT license does not relicense them.

## Libraries in the Windows installer

The Windows installer includes unmodified GTK 3 libraries and symbolic Adwaita
icons from the MSYS2 project. They are separate DLL files that you can replace.
Most use the LGPL 2.1 or later (GTK, GLib, Pango, GdkPixbuf, librsvg, FriBidi,
libthai, libintl, libiconv) or permissive licenses. JBIG-KIT (`libjbig-0.dll`)
uses the GPL 2. The Adwaita icons use the LGPL 3 or CC BY-SA 3.0.

`licenses\libraries` in the installation folder holds every license text, and
`licenses\windows-packages.txt` lists the exact packages (`windows/packages.lock`
in this repository). MSYS2 publishes the source and build script of each version
at https://repo.msys2.org/mingw/sources/, for example
`mingw-w64-gtk3-3.24.52-1.src.tar.zst`. The installer is made with NSIS
(zlib/libpng license).

## Original seasonal artwork

The four seasonal landscapes were generated specifically for Roozlet with OpenAI image generation on 2026-10-11 and are distributed by the owner under the project MIT license. They are imagined scenery, not stock photographs of an identified place. Provenance and SHA-256 checksums are in `data/themes/seasons/ATTRIBUTION.md` and `manifest.json`. No reference UI screenshots are embedded in the scenes.
