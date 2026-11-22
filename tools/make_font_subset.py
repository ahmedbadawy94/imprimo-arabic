"""Build the embedded slug font: a cp1252 subset of DejaVu Sans Condensed + its metrics.

Run with the Python Imprimo environment (needs fonttools):
    python tools/make_font_subset.py
Writes crates/imprimo-core/assets/slug-font.ttf and slug-font.json.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, "..", "crates", "imprimo-core", "assets")
sys.path.insert(0, os.path.join(HERE, "..", "..", "imprimo"))

from imprimo.fonts import font_data  # noqa: E402

d = font_data()
with open(os.path.join(ASSETS, "slug-font.ttf"), "wb") as f:
    f.write(d.pop("data"))
with open(os.path.join(ASSETS, "slug-font.json"), "w") as f:
    json.dump(d, f)
print("ok")
