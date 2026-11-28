"""Icons of Imprimo RS from the two 1024 px exports in packaging/icon (Icon Composer, by Maxim).

  ../imprimo/.venv/bin/python tools/make_icons.py      (needs Pillow; macOS for iconutil)

violet = the app icon (Finder, Launchpad, Windows .exe, Linux); white = the Dock icon
while the accent colour is blue (the app switches the Dock icon at run time).
"""
import os
import shutil
import subprocess
import tempfile

from PIL import Image, ImageFilter

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "packaging", "icon")
ASSETS = os.path.join(ROOT, "crates", "imprimo-app", "assets")

violet = Image.open(os.path.join(SRC, "imprimo-rs-violet-1024.png")).convert("RGBA")
white = Image.open(os.path.join(SRC, "imprimo-rs-white-1024.png")).convert("RGBA")


def size(img, px):
    return img.resize((px, px), Image.LANCZOS)


def mac_grid(img):
    """Apple's macOS icon grid: the squircle is 824 px of the 1024 canvas, centred, with a
    soft shadow below – the exports fill the whole canvas and would look bigger in the Dock."""
    body = size(img, 824)
    canvas = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    shadow = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    mask = body.getchannel("A").point(lambda a: int(a * 0.35))
    shadow.paste((0, 0, 0, 255), (100, 112), mask)
    shadow = shadow.filter(ImageFilter.GaussianBlur(14))
    canvas.alpha_composite(shadow)
    canvas.alpha_composite(body, (100, 100))
    return canvas


mac_violet = mac_grid(violet)
mac_white = mac_grid(white)


# macOS .icns
tmp = tempfile.mkdtemp()
iconset = os.path.join(tmp, "imprimo.iconset")
os.makedirs(iconset)
for base in (16, 32, 128, 256, 512):
    size(mac_violet, base).save(os.path.join(iconset, f"icon_{base}x{base}.png"))
    size(mac_violet, base * 2).save(os.path.join(iconset, f"icon_{base}x{base}@2x.png"))
subprocess.run(["iconutil", "-c", "icns", iconset, "-o", os.path.join(ROOT, "packaging", "imprimo.icns")], check=True)
shutil.rmtree(tmp)

# Windows .ico
violet.save(os.path.join(SRC, "imprimo-rs.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

# in the app: window / Linux icon, top bar logo, Dock icons
size(violet, 256).save(os.path.join(ASSETS, "icon.png"), optimize=True)
size(violet, 96).save(os.path.join(ASSETS, "logo-dark.png"), optimize=True)
size(white, 96).save(os.path.join(ASSETS, "logo-white.png"), optimize=True)
size(mac_violet, 512).save(os.path.join(ASSETS, "dock-violet.png"), optimize=True)
size(mac_white, 512).save(os.path.join(ASSETS, "dock-white.png"), optimize=True)
print("icons written")
