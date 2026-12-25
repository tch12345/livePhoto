#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
ANDROID_DIR="$REPO_ROOT/android-companion"
DIST_DIR="$REPO_ROOT/dist"
APK_OUT="$DIST_DIR/LivePhoto-Bridge-android.apk"

if [[ -z "${ANDROID_HOME:-}" && -z "${ANDROID_SDK_ROOT:-}" ]]; then
  echo "Error: ANDROID_HOME or ANDROID_SDK_ROOT is not set." >&2
  exit 1
fi

if [[ -x "$ANDROID_DIR/gradlew" ]]; then
  GRADLE_CMD="$ANDROID_DIR/gradlew"
elif command -v gradle >/dev/null 2>&1; then
  GRADLE_CMD="gradle"
else
  echo "Error: Neither android-companion/gradlew nor system 'gradle' was found in PATH." >&2
  exit 1
fi

mkdir -p "$DIST_DIR"
cd "$ANDROID_DIR"

echo "==> [1/4] Running pure-Kotlin unit tests (MotionPhotoCodec, TransferProtocol, StudioTrimPlan, LocalHttpServer)..."
"$GRADLE_CMD" testDebugUnitTest --no-daemon

# Ensure the release APK is always v1+v2 signed so any Android device can install it directly.
TEMP_SIGNING_DIR=""
cleanup() {
  if [[ -n "$TEMP_SIGNING_DIR" && -d "$TEMP_SIGNING_DIR" ]]; then
    rm -rf "$TEMP_SIGNING_DIR"
  fi
}
trap cleanup EXIT

if [[ -z "${LP_KEYSTORE_PATH:-}" ]]; then
  if command -v keytool >/dev/null 2>&1; then
    echo "==> [2/4] Generating ephemeral release signing keystore..."
    TEMP_SIGNING_DIR="$(mktemp -d)"
    TEMP_KEYSTORE="$TEMP_SIGNING_DIR/release-signing.jks"
    keytool -genkeypair -v \
      -keystore "$TEMP_KEYSTORE" \
      -storepass "livephotobridge" \
      -alias "livephotobridge" \
      -keypass "livephotobridge" \
      -keyalg RSA \
      -keysize 2048 \
      -validity 10000 \
      -dname "CN=LivePhoto Bridge, OU=LivePhoto Studio, O=LivePhoto Studio, L=Local, S=Local, C=US" >/dev/null 2>&1
    export LP_KEYSTORE_PATH="$TEMP_KEYSTORE"
    export LP_KEYSTORE_PASSWORD="livephotobridge"
    export LP_KEY_ALIAS="livephotobridge"
    export LP_KEY_PASSWORD="livephotobridge"
  else
    echo "==> [2/4] keytool not found; falling back to Gradle debug signingConfig for release APK..."
  fi
else
  echo "==> [2/4] Using provided release signing keystore ($LP_KEYSTORE_PATH)..."
fi

echo "==> [3/4] Building signed release APK..."
"$GRADLE_CMD" assembleRelease --no-daemon

BUILT_APK="$ANDROID_DIR/app/build/outputs/apk/release/app-release.apk"
if [[ ! -f "$BUILT_APK" ]]; then
  echo "Error: Expected release APK not found at $BUILT_APK" >&2
  exit 1
fi

echo "==> [4/4] Copying signed APK to $APK_OUT..."
cp -f "$BUILT_APK" "$APK_OUT"

echo ""
echo "Build complete:"
echo "  Android APK : $APK_OUT ($(du -h "$APK_OUT" | awk '{print $1}'))"
