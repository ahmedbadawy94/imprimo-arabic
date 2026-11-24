#!/bin/sh
# Launch the debug app with a settings JSON and a PDF, capture its windows (macOS).
#   tools/shot.sh settings.json file.pdf out.png [seconds]
# The app runs with its own settings folder (IMPRIMO_CONFIG_DIR) – the user's settings and a
# running Imprimo are never touched; only windows of the launched process are captured.
# IMPRIMO_DEBUG_WINDOW=… opens a panel too; every window is saved: out.png, out-2.png, …
CFG_DIR=$(mktemp -d -t imprimo-shot)
cp "$1" "$CFG_DIR/settings.json"
IMPRIMO_CONFIG_DIR="$CFG_DIR" ./target/debug/imprimo "$2" >/dev/null 2>&1 &
APP=$!
sleep "${4:-4}"
N=1
for WID in $(swift -e "import CoreGraphics; let l = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as! [[String: Any]]; for w in l { if (w[\"kCGWindowOwnerPID\"] as? Int) == $APP, (w[\"kCGWindowLayer\"] as? Int) == 0 { print(w[\"kCGWindowNumber\"]!) } }" 2>/dev/null); do
  OUT="$3"; [ $N -gt 1 ] && OUT="${3%.png}-$N.png"
  screencapture -x -o -l "$WID" "$OUT" && sips -Z 1500 "$OUT" >/dev/null
  N=$((N+1))
done
kill $APP 2>/dev/null
rm -rf "$CFG_DIR"
