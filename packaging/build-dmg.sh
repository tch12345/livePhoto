#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

APP_NAME="LivePhoto Studio"
BINARY_NAME="livephoto-studio"
DIST_DIR="$REPO_ROOT/dist"
APP_BUNDLE="$DIST_DIR/${APP_NAME}.app"
STAGING_DIR="$DIST_DIR/.dmg-staging"
DMG_PATH="$DIST_DIR/LivePhoto-Studio-arm64.dmg"

CARGO_EXTRA_ARGS=()
for arg in "$@"; do
  CARGO_EXTRA_ARGS+=("$arg")
done

echo "==> [1/5] Ensuring macOS app icons exist..."
if [[ ! -f "$REPO_ROOT/src-tauri/icons/icon.icns" || ! -f "$REPO_ROOT/src-tauri/icons/icon.png" ]]; then
  mkdir -p /tmp/swift-module-cache
  swift -module-cache-path /tmp/swift-module-cache "$REPO_ROOT/packaging/generate-icon.swift" "$REPO_ROOT/src-tauri/icons"
fi

echo "==> [2/5] Building release binary (${BINARY_NAME})..."
cargo build --release -p "${BINARY_NAME}" ${CARGO_EXTRA_ARGS[@]+"${CARGO_EXTRA_ARGS[@]}"}

BIN_PATH="$REPO_ROOT/target/release/${BINARY_NAME}"
if [[ ! -x "$BIN_PATH" ]]; then
  echo "Error: expected binary at $BIN_PATH" >&2
  exit 1
fi

echo "==> [3/5] Assembling ${APP_NAME}.app bundle..."
rm -rf "$APP_BUNDLE" "$STAGING_DIR" "$DMG_PATH"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$BIN_PATH" "$APP_BUNDLE/Contents/MacOS/${BINARY_NAME}"
chmod +x "$APP_BUNDLE/Contents/MacOS/${BINARY_NAME}"
cp "$REPO_ROOT/target/release/livephoto" "$APP_BUNDLE/Contents/MacOS/livephoto"
cp "$REPO_ROOT/packaging/Info.plist" "$APP_BUNDLE/Contents/Info.plist"
# One version number, in Cargo.toml.
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$REPO_ROOT/Cargo.toml" | head -1)"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$APP_BUNDLE/Contents/Info.plist"
cp -R "$REPO_ROOT"/packaging/*.lproj "$APP_BUNDLE/Contents/Resources/"
cp "$REPO_ROOT/src-tauri/icons/icon.icns" "$APP_BUNDLE/Contents/Resources/icon.icns"

echo "==> [4/5] Applying ad-hoc code signature..."
codesign --force --deep --sign - "$APP_BUNDLE"
codesign --verify --deep --strict "$APP_BUNDLE"

echo "==> [5/5] Creating compressed DMG installer..."
mkdir -p "$STAGING_DIR"
cp -R "$APP_BUNDLE" "$STAGING_DIR/${APP_NAME}.app"
ln -s /Applications "$STAGING_DIR/Applications"

hdiutil create \
  -volname "${APP_NAME}" \
  -srcfolder "$STAGING_DIR" \
  -ov \
  -format UDZO \
  "$DMG_PATH"

rm -rf "$STAGING_DIR"

echo ""
echo "Build complete:"
echo "  App Bundle : $APP_BUNDLE"
echo "  DMG Image  : $DMG_PATH ($(du -h "$DMG_PATH" | awk '{print $1}'))"
