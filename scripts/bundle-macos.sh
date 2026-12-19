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
# Symbols stay out of the .app; CI uploads dist/sim.dSYM to Sentry.
if [ -d "$BIN.dSYM" ]; then
  cp -R "$BIN.dSYM" dist/sim.dSYM
else
  echo "warning: $BIN.dSYM not found, crash stacks will not be symbolicated" >&2
fi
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
# Sign: Developer ID if MACOS_SIGN_IDENTITY is set (then notarize if Apple credentials are set),
# otherwise ad-hoc (launches on Apple Silicon, but Gatekeeper still warns after download).
if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
  codesign --force --deep --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$APP"
else
  codesign --force --deep --sign - "$APP"
fi
if [ -n "${MACOS_SIGN_IDENTITY:-}" ] && [ -n "${APPLE_ID:-}" ]; then
  ditto -c -k --keepParent "$APP" dist/notarize.zip
  xcrun notarytool submit dist/notarize.zip --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
    --password "$APPLE_APP_PASSWORD" --wait
  xcrun stapler staple "$APP"
  rm dist/notarize.zip
fi
(cd dist && ditto -c -k --keepParent "Transportation Sim.app" "sim-macos-$VERSION.zip")
echo "dist/sim-macos-$VERSION.zip"
