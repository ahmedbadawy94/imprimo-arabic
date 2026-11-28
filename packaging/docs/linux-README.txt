IMPRIMO {V} for Linux
=====================

Start
-----
1. Extract the ZIP (e.g. into ~/Applications).
2. Run ./imprimo (in a terminal or by double-click).
3. On first start Imprimo adds itself to the applications menu (name and icon in the
   dock and the app grid). If the folder is moved, the entry is updated by itself.

Choose the right package: Imprimo-…-linux-x86_64.zip for usual PCs, Imprimo-…-linux-arm64.zip
for ARM (Raspberry Pi 5, ARM laptops, virtual machines on a Mac with Apple Silicon).
"Exec format error" = the other one is needed.

Libraries
---------
Imprimo needs the usual desktop libraries. If it doesn't start, install them:
    Ubuntu / Debian:  sudo apt install libxkbcommon-x11-0 libx11-xcb1 libfontconfig1
    Fedora:           sudo dnf install libxkbcommon-x11 libX11-xcb fontconfig
Without the X11 libraries Imprimo runs on Wayland (dragging PDFs into the window then doesn't work).

If it doesn't start
-------------------
Run ./imprimo in a terminal – it prints the error. Unexpected errors are also written to
~/.config/imprimo/imprimo-error.log (Help → Report a problem sends it with the report).

License
-------
Imprimo is free software under the GNU GPL v3.0 or later (LICENSE.txt), provided as is,
without warranty. Bundled libraries and their licenses: THIRD-PARTY-NOTICES.txt.
Source code and new versions: https://github.com/imprimo-imposition/imprimo
