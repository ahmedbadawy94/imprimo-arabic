# Imprimo – Arabic edition (modified version)

This is a modified copy of **Imprimo 0.9** (https://github.com/imprimo-imposition/imprimo),
the free imposition program for print-ready PDFs.

* Original author: **Maxim Darák**, with students of SOŠ služieb, Košická 20, Prešov,
  field of study GTM – print media graphic designer (SOČ project).
* License: **GNU GPL v3.0 or later** (`LICENSE`). This modified version is distributed under
  the same license, together with its source code, as the license requires.
* Bundled third-party libraries keep their own licenses and notices: `THIRD-PARTY-NOTICES.txt`,
  `packaging/LICENSE-MuPDF.txt` (MuPDF, AGPL-3.0), `LICENSE-pdfium-binaries.txt`.

Nothing in this copy changes the page content of an imposed PDF: pages stay vector form
XObjects, no colour conversion, no rasterizing, no transparency flattening.

## What was changed here

1. **Arabic interface.** The full UI text table (`crates/imprimo-core/assets/strings.json`,
   1003 keys) is translated to Arabic; `العربية` is in *Settings → Language* and is also
   picked up from the system locale.
2. **Right-to-left layout.** Labels, hints, section headers and checkbox texts align right in
   Arabic (`Theme.rtl` in `crates/imprimo-app/ui/widgets.slint`, set from Rust). Slint has no
   whole-window RTL mirroring, so panels keep their left/right order; text runs correctly and
   mixed Arabic/Latin lines are shaped and ordered by the text engine.
3. **Modern look.** The design system in `widgets.slint` was refreshed: cooler neutral
   surfaces, softer dividers, indigo accent, 7 px radii, 28 px controls.
4. **Digital press sheet 32 × 48 cm** added to the sheet presets (`settings.rs`).
5. **Safety area.** A dashed 5 mm guide inside every piece shows where text and logos should
   stay; preview only, never printed (`preview.rs`).
6. **Common trim sizes** (`DESIGN_PRESETS`) for pieces and covers, including 29.7 × 42 cm.
7. **Pictures as input.** JPEG and PNG artwork is converted to a print-ready PDF page
   (`crates/imprimo-app/src/import.rs`): a wide picture (2:1) is read as a spread and split
   into front and back (front on the right, the Arabic order; the pages can be reordered in
   the Pages panel). The page gets the closest common trim size.

## Build

Same as upstream (`README.md`): Rust stable, then

```
tools/fetch_pdfium.sh            # once, the preview library
cargo run -p imprimo-app         # run
cargo test -p imprimo-core       # tests
tools/package_mac.sh             # macOS package
```

Windows and Linux packages are built by `.github/workflows/build.yml`
(Actions → Build → Run workflow; tick `macos` to build the macOS package too).

Note for the sandbox this fork was developed in: no fontconfig development package and no
clang were available there, so the local test build used a hand-written `fontconfig.pc` and a
pip-installed libclang. Nothing in the source depends on that.
