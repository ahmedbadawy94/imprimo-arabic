#!/bin/sh
# Launch the app with a settings JSON and a PDF, capture its windows (macOS, debug build).
#   tools/shot.sh settings.json file.pdf out.png [seconds]
# IMPRIMO_DEBUG_WINDOW=cover|spots|examples|about|report opens that window too;
# every window is saved: out.png, out-2.png, …
CFG="$HOME/Library/Application Support/sk.Imprimo.Imprimo/settings.json"
mkdir -p "$(dirname "$CFG")"
cp "$1" "$CFG"
pkill -f "target/debug/imprimo" 2>/dev/null
./target/debug/imprimo "$2" >/dev/null 2>&1 &
sleep "${4:-4}"
N=1
for WID in $(swift -e 'import CoreGraphics; let l = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as! [[String: Any]]; for w in l { if let o = w["kCGWindowOwnerName"] as? String, o.lowercased().contains("imprimo"), (w["kCGWindowLayer"] as? Int) == 0 { print(w["kCGWindowNumber"]!) } }' 2>/dev/null); do
  OUT="$3"; [ $N -gt 1 ] && OUT="${3%.png}-$N.png"
  screencapture -x -o -l "$WID" "$OUT" && sips -Z 1500 "$OUT" >/dev/null
  N=$((N+1))
done
pkill -f "target/debug/imprimo"
