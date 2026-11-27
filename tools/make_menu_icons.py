"""Menu icons: Lucide SVGs from crates/imprimo-app/ui/icons drawn in a fixed gray at 36 px.

macOS menus get the icon as a picture (muda, not a template image), so it does not follow
light / dark by itself: the app picks the -l (dark lines, light menu) or -d variant.
  python3 tools/make_menu_icons.py
"""
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICONS = os.path.join(ROOT, "crates", "imprimo-app", "ui", "icons")
OUT = os.path.join(ICONS, "menu")
NAMES = [
    "folder-open", "folder", "wand-sparkles", "clock", "save", "copy", "package", "file-output", "log-out",
    "settings-2", "download", "upload",
    "droplet", "book-open", "folder-down", "files",
    "square", "layout-grid", "zoom-in", "zoom-out", "maximize", "scan",
    "file-text", "lightbulb", "keyboard", "info", "settings", "scroll-text", "refresh-cw", "bug", "code", "heart",
]
COLORS = {"l": "#3A3A3F", "d": "#DCDCE0"}
os.makedirs(OUT, exist_ok=True)
for name in NAMES:
    svg = open(os.path.join(ICONS, name + ".svg")).read()
    svg = re.sub(r'width="24"', 'width="36"', svg, count=1)
    svg = re.sub(r'height="24"', 'height="36"', svg, count=1)
    for suffix, col in COLORS.items():
        out = svg.replace('stroke="currentColor"', f'stroke="{col}"').replace('fill="currentColor"', f'fill="{col}"')
        open(os.path.join(OUT, f"{name}-{suffix}.svg"), "w").write(out)
print(len(NAMES), "menu icons")
