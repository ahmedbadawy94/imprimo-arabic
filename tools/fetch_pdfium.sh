#!/bin/sh
# Download the pdfium library (bblanchon/pdfium-binaries, close to the pdfium build the
# Python Imprimo uses through pypdfium2) into vendor/pdfium/<platform>/.
#   tools/fetch_pdfium.sh                 # this machine
#   tools/fetch_pdfium.sh mac-univ win-x64 linux-x64
set -e
TAG="${PDFIUM_TAG:-chromium/8138}"
cd "$(dirname "$0")/.."
if [ $# -eq 0 ]; then
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) set -- mac-arm64 ;;
    Darwin-x86_64) set -- mac-x64 ;;
    Linux-x86_64) set -- linux-x64 ;;
    Linux-aarch64) set -- linux-arm64 ;;
    *) echo "unknown platform, name one: mac-univ win-x64 linux-x64 …"; exit 1 ;;
  esac
fi
for P in "$@"; do
  D="vendor/pdfium/$P"
  mkdir -p "$D"
  echo "pdfium $TAG → $D"
  curl -sSfL "https://github.com/bblanchon/pdfium-binaries/releases/download/$TAG/pdfium-$P.tgz" | tar -xz -C "$D"
done
