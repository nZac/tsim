#!/usr/bin/env bash
# Builds a macOS .app bundle and zip. Usage: scripts/bundle-macos.sh [target-triple]
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET="${1:-}"
if [ -n "$TARGET" ]; then
  cargo build --release --target "$TARGET"
  BIN="target/$TARGET/release/sim"
else
  cargo build --release
  BIN="target/release/sim"
fi

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP="dist/Transportation Sim.app"
rm -rf dist && mkdir -p "$APP/Contents/MacOS"
cp "$BIN" "$APP/Contents/MacOS/sim"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Transportation Sim</string>
  <key>CFBundleIdentifier</key><string>dev.springblock.sim</string>
  <key>CFBundleExecutable</key><string>sim</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
# Ad-hoc sign so the bundle launches on Apple Silicon.
codesign --force --deep --sign - "$APP" 2>/dev/null || true
(cd dist && ditto -c -k --keepParent "Transportation Sim.app" "sim-macos-$VERSION.zip")
echo "dist/sim-macos-$VERSION.zip"
