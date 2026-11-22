#!/bin/sh
# Launch the app with a settings JSON and a PDF, capture the window (macOS).
#   tools/shot.sh settings.json file.pdf out.png [seconds]
CFG="$HOME/Library/Application Support/sk.Imprimo.Imprimo/settings.json"
mkdir -p "$(dirname "$CFG")"
cp "$1" "$CFG"
pkill -f "target/debug/imprimo" 2>/dev/null
./target/debug/imprimo "$2" >/dev/null 2>&1 &
sleep "${4:-4}"
WID=$(swift -e 'import CoreGraphics; let l = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as! [[String: Any]]; for w in l { if let o = w["kCGWindowOwnerName"] as? String, o.lowercased().contains("imprimo"), (w["kCGWindowLayer"] as? Int) == 0 { print(w["kCGWindowNumber"]!) } }' 2>/dev/null | head -1)
screencapture -x -o -l "$WID" "$3" && sips -Z 1500 "$3" >/dev/null
pkill -f "target/debug/imprimo"
