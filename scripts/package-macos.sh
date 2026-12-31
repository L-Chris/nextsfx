#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --release -p tinysfx-app
mkdir -p dist
app='dist/nextsfx.app'
mkdir -p "$app/Contents/MacOS"
cp "${CARGO_TARGET_DIR:-target}/release/nextsfx" "$app/Contents/MacOS/nextsfx"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>nextsfx</string>
  <key>CFBundleIdentifier</key><string>org.nextsfx.desktop</string>
  <key>CFBundleName</key><string>nextsfx</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
mkdir -p "$app/Contents/Resources"
cp -R samples "$app/Contents/Resources/"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
