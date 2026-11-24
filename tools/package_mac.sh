#!/bin/sh
# macOS package: universal "Imprimo RS.app" (arm64 + x86_64) with pdfium, zipped.
#   tools/package_mac.sh            → dist/Imprimo-rs-<version>-macOS.zip
set -e
cd "$(dirname "$0")/.."
V=$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')
VN=${V%%-*} # macOS wants plain numbers in the bundle version (0.9.0-beta.1 → 0.9.0)
export MACOSX_DEPLOYMENT_TARGET=11.0
[ -f vendor/pdfium/mac-univ/lib/libpdfium.dylib ] || tools/fetch_pdfium.sh mac-univ
cargo build --release -p imprimo-app --target aarch64-apple-darwin
cargo build --release -p imprimo-app --target x86_64-apple-darwin

APP="dist/Imprimo RS.app"
rm -rf dist && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/imprimo" \
  target/aarch64-apple-darwin/release/imprimo target/x86_64-apple-darwin/release/imprimo
cp vendor/pdfium/mac-univ/lib/libpdfium.dylib "$APP/Contents/Frameworks/"
cp packaging/imprimo.icns "$APP/Contents/Resources/"
cp LICENSE THIRD-PARTY-NOTICES.txt crates/imprimo-core/assets/LICENSE-DejaVu.txt packaging/LICENSE-MuPDF.txt "$APP/Contents/Resources/"
cp -R vendor/pdfium/mac-univ/LICENSE "$APP/Contents/Resources/LICENSE-pdfium-binaries.txt"
if [ -d ../imprimo/examples ]; then
  mkdir -p "$APP/Contents/Resources/examples"
  cp ../imprimo/examples/*.pdf ../imprimo/examples/*.md "$APP/Contents/Resources/examples/" 2>/dev/null || true
fi
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleAllowMixedLocalizations</key><true/>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>Imprimo RS</string>
  <key>CFBundleExecutable</key><string>imprimo</string>
  <key>CFBundleIconFile</key><string>imprimo.icns</string>
  <key>CFBundleIdentifier</key><string>sk.darak.imprimo.rs</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>sk</string></array>
  <key>CFBundleName</key><string>Imprimo RS</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VN</string>
  <key>CFBundleVersion</key><string>$VN</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDocumentTypes</key><array><dict>
    <key>CFBundleTypeName</key><string>PDF</string>
    <key>CFBundleTypeRole</key><string>Viewer</string>
    <key>LSHandlerRank</key><string>Alternate</string>
    <key>LSItemContentTypes</key><array><string>com.adobe.pdf</string></array>
  </dict><dict>
    <key>CFBundleTypeName</key><string>Imprimo project</string>
    <key>CFBundleTypeRole</key><string>Editor</string>
    <key>LSHandlerRank</key><string>Owner</string>
    <key>CFBundleTypeExtensions</key><array><string>imprimo</string></array>
    <key>CFBundleTypeIconFile</key><string>imprimo.icns</string>
  </dict></array>
  <key>NSHumanReadableCopyright</key><string>© Maxim Darák</string>
  <key>NSRequiresAquaSystemAppearance</key><false/>
</dict>
</plist>
PLIST
# ad-hoc signature (needed on Apple Silicon after the bundle was assembled)
xattr -cr "$APP"
codesign --force --deep -s - "$APP"
sed "s/{V}/$V/" packaging/mac-README.txt > dist/README.txt
cp LICENSE dist/LICENSE.txt
cp THIRD-PARTY-NOTICES.txt dist/
(cd dist && zip -qry "Imprimo-rs-$V-macOS.zip" "Imprimo RS.app" README.txt LICENSE.txt THIRD-PARTY-NOTICES.txt)
ls -la dist
