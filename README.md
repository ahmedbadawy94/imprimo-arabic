# Imprimo (Rust port) – work in progress

A port of [Imprimo](https://github.com/imprimo-imposition/imprimo) 0.8.1 (Python + PySide6)
to Rust: one small native binary for macOS, Windows and Linux.

Imprimo imposes print-ready PDFs (business cards, labels, booklets, signatures, cut & stack,
posters, gang runs) with PDF/X export and extra layers (varnish, white, die-cut, foil).
Page content is never changed: pages are placed as vector Form XObjects – no rasterizing,
no color conversion, no transparency flattening.

## Layout

```
crates/imprimo-core   library: geometry, analyze, plan (all modes), signatures, crease,
                      rendering (marks, slug, layers/OCG, fold dummy), PDF/X export – lopdf
crates/imprimo-cli    command line: imprimo-cli in.pdf out.pdf --set mode=booklet
crates/imprimo-app    desktop app (Slint, pdfium preview)
tools/compare.py      runs the Python and the Rust version on the same cases and compares
                      the PDFs (operators, XObjects, PDF/X metadata, pdfium rendering)
tools/make_font_subset.py  builds the embedded slug font (cp1252 subset of DejaVu Sans Condensed)
```

Texts (SK + EN) are in `crates/imprimo-core/assets/strings.json`, exported from the Python
`imprimo/i18n.py`; the SK and EN key sets are equal (unit test).

## Working

```bash
cargo test -p imprimo-core
cargo build --release -p imprimo-cli
../imprimo/.venv/bin/python tools/compare.py            # needs the Python checkout next to this one
../imprimo/.venv/bin/python tools/compare.py --files a.pdf b.pdf
```

Author: Maxim Darák, with students of SOŠ služieb, Košická 20, Prešov, field of study GTM
(SOČ project). Code is written with AI assistance. License: GPL-3.0-or-later.
