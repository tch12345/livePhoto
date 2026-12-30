#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

DIST_DIR="$REPO_ROOT/dist"
STAGING_DIR="$DIST_DIR/.ipa-staging"
APP_BUNDLE="$STAGING_DIR/Payload/LivePhotoReceiver.app"
IPA_PATH="$DIST_DIR/LivePhoto-Receiver-ios.ipa"

echo "==> [1/4] Preparing iOS/iPadOS app bundle staging..."
rm -rf "$STAGING_DIR" "$IPA_PATH"
mkdir -p "$APP_BUNDLE"

echo "==> Building the Rust core..."
source packaging/build-mobile-core.sh swift aarch64-apple-ios

SDK_PATH="$(xcrun --sdk iphoneos --show-sdk-path)"
SWIFT_SOURCES=()
while IFS= read -r f; do
  SWIFT_SOURCES+=("$f")
done < <(find "$REPO_ROOT/ios-companion/Sources" -name '*.swift' | sort)

if [[ ${#SWIFT_SOURCES[@]} -eq 0 ]]; then
  echo "Error: no Swift sources found under $REPO_ROOT/ios-companion/Sources" >&2
  exit 1
fi

echo "==> [2/4] Compiling ${#SWIFT_SOURCES[@]} Swift source files for arm64-apple-ios16.0..."
xcrun --sdk iphoneos swiftc \
  -O \
  -parse-as-library \
  -sdk "$SDK_PATH" \
  -target arm64-apple-ios16.0 \
  -framework SwiftUI \
  -framework UIKit \
  -framework AVFoundation \
  -framework CoreGraphics \
  -framework CoreImage \
  -framework CoreMedia \
  -framework CoreVideo \
  -framework ImageIO \
  -framework UniformTypeIdentifiers \
  -framework Network \
  -framework Photos \
  -framework PhotosUI \
  -I "$CORE_DIR" \
  "${SWIFT_SOURCES[@]}" \
  "$CORE_DIR/LivePhotoCore.swift" \
  "$CORE_DIR/liblivephoto_ffi.a" \
  -o "$APP_BUNDLE/LivePhotoReceiver"
chmod +x "$APP_BUNDLE/LivePhotoReceiver"

echo "==> [3/4] Copying Info.plist, .lproj localizations, and generating iPhone & iPad app icons..."
cp "$REPO_ROOT/ios-companion/Info.plist" "$APP_BUNDLE/Info.plist"
plutil -lint "$APP_BUNDLE/Info.plist"
if [[ -d "$REPO_ROOT/ios-companion/Resources" ]]; then
  for lproj in "$REPO_ROOT/ios-companion/Resources/"*.lproj; do
    [[ -d "$lproj" ]] || continue
    cp -R "$lproj" "$APP_BUNDLE/"
    for sfile in "$lproj/"*.strings; do
      [[ -f "$sfile" ]] || continue
      plutil -lint "$sfile"
    done
  done
fi
printf 'APPL????' > "$APP_BUNDLE/PkgInfo"

if [[ -f "$REPO_ROOT/src-tauri/icons/icon.png" ]]; then
  sips -z 120 120 "$REPO_ROOT/src-tauri/icons/icon.png" --out "$APP_BUNDLE/AppIcon60x60@2x.png" >/dev/null
  sips -z 180 180 "$REPO_ROOT/src-tauri/icons/icon.png" --out "$APP_BUNDLE/AppIcon60x60@3x.png" >/dev/null
  sips -z 152 152 "$REPO_ROOT/src-tauri/icons/icon.png" --out "$APP_BUNDLE/AppIcon76x76@2x.png" >/dev/null
  sips -z 167 167 "$REPO_ROOT/src-tauri/icons/icon.png" --out "$APP_BUNDLE/AppIcon83.5x83.5@2x.png" >/dev/null
fi

echo "==> [4/4] Packaging unsigned .ipa (for Sideloadly / AltStore / SideStore / Xcode)..."
(cd "$STAGING_DIR" && zip -qr -y "$IPA_PATH" Payload)
rm -rf "$STAGING_DIR"

echo ""
echo "Build complete:"
echo "  iOS/iPadOS IPA : $IPA_PATH ($(du -h "$IPA_PATH" | awk '{print $1}'))"
