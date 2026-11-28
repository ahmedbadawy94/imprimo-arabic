"""Write THIRD-PARTY-NOTICES.txt for the Rust build: the main components, every Rust
crate compiled into the app (macOS, Windows, Linux) with its license, and the assets.

    python3 tools/make_notices.py
"""
import os
import subprocess

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu")

HEAD = """Imprimo – third-party notices (Rust build)
==========================================

Imprimo itself is licensed under the GNU General Public License v3.0 or later
(see LICENSE). Copyright (C) Maxim Darák.

Imprimo uses and, in the release packages, bundles the components listed below.
Each remains under its own license; the license texts are at the project pages
(crates: https://crates.io/crates/<name>).


Main components
---------------

Slint – GUI toolkit, SixtyFPS GmbH
  GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0
  Imprimo uses Slint under the GNU GPL v3.0.  https://slint.dev  ·  https://github.com/slint-ui/slint

PDFium – PDF rendering for the preview (Google / Foxit)
  BSD-3-Clause and Apache-2.0 (with the licenses of its third-party parts),
  binaries from https://github.com/bblanchon/pdfium-binaries (MIT for the build scripts).
  The full list of licenses is shipped as LICENSE-pdfium-binaries.txt / in the
  licenses folder of that project.  Loaded as a separate shared library.

MuPDF – the separations preview (plates, overprint, ink coverage), Artifex Software
  GNU Affero General Public License v3.0 (AGPL-3.0), compatible with Imprimo's GPL-3.0
  (GPL-3.0 section 13).  Built into the app from source by the mupdf-sys crate
  (https://github.com/messense/mupdf-rs).  https://mupdf.com  ·  source: https://github.com/ArtifexSoftware/mupdf
  MuPDF includes: FreeType (FTL), HarfBuzz (MIT), jbig2dec (AGPL-3.0), libjpeg (IJG),
  Little CMS (MIT), OpenJPEG (BSD-2-Clause), zlib (zlib), Gumbo (Apache-2.0),
  Brotli (MIT), MuJS (ISC) and the URW Base 35 fonts (AGPL-3.0 / GPL with font exception).
  Text: LICENSE-MuPDF.txt (in the package).
lopdf – reading and writing PDF files – MIT  ·  https://github.com/J-F-Liu/lopdf
tiny-skia – composing the preview – BSD-3-Clause  ·  https://github.com/linebender/tiny-skia
pdfium-render – PDFium bindings – MIT OR Apache-2.0  ·  https://github.com/ajrcarey/pdfium-render
rfd – native file dialogs – MIT  ·  https://github.com/PolyMeilex/rfd
winit – windows and events – Apache-2.0  ·  https://github.com/rust-windowing/winit


Assets
------
"""


def crates():
    rows = set()
    for tg in TARGETS:
        out = subprocess.run(["cargo", "tree", "-p", "imprimo-app", "-e", "normal", "--prefix", "none",
                              "--format", "{p}|{l}", "--target", tg],
                             cwd=ROOT, capture_output=True, text=True).stdout
        for line in out.splitlines():
            line = line.replace(" (*)", "").strip()
            if "|" not in line:
                continue
            p, lic = line.split("|", 1)
            p = p.split(" (")[0].strip()
            if p.startswith("imprimo"):
                continue
            rows.add((p, lic.strip() or "see crates.io"))
    return sorted(rows, key=lambda r: r[0].lower())


def main():
    with open(os.path.join(ROOT, "packaging", "notices-assets.txt"), encoding="utf-8") as f:
        assets = f.read().split("\n", 2)[-1]          # without the old heading
    lines = [HEAD + assets.rstrip() + "\n\n\nRust crates compiled into Imprimo\n---------------------------------\n"]
    for p, lic in crates():
        lines.append(f"{p} – {lic}")
    with open(os.path.join(ROOT, "THIRD-PARTY-NOTICES.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(len(lines) - 1, "crates")


if __name__ == "__main__":
    main()
