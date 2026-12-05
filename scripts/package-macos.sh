#!/usr/bin/env bash
# Builds "UniCou Proctor.app" so macOS knows the unicou-proctor:// scheme (it is declared in Info.plist; a bare binary cannot register it).
set -euo pipefail
cd "$(dirname "$0")/.."
# Same deterministic build as the release workflow, so the executable's hash matches the signed manifest.
./scripts/build-release.sh
APP="target/UniCou Proctor.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/unicou-proctor "$APP/Contents/MacOS/unicou-proctor"
VERSION=$(cargo pkgid -p unicou-proctor | sed 's/.*[#@]//')
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>tw.unicou.proctor</string>
  <key>CFBundleName</key><string>UniCou Proctor</string>
  <key>CFBundleExecutable</key><string>unicou-proctor</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>CFBundleURLTypes</key><array><dict>
    <key>CFBundleURLName</key><string>UniCou Proctor</string>
    <key>CFBundleURLSchemes</key><array><string>unicou-proctor</string></array>
  </dict></array>
</dict></plist>
PLIST
echo "built: $APP (copy to /Applications and open it once so LaunchServices registers the scheme)"
