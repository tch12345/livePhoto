#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
ANDROID_DIR="$REPO_ROOT/android-companion"
DIST_DIR="$REPO_ROOT/dist"
APK_OUT="$DIST_DIR/LivePhoto-Bridge-android.apk"

# Android Studio's usual places, so the script also works in a plain terminal.
if [[ -z "${ANDROID_HOME:-}" && -z "${ANDROID_SDK_ROOT:-}" && -d "$HOME/Library/Android/sdk" ]]; then
  export ANDROID_HOME="$HOME/Library/Android/sdk"
fi
if [[ -z "${JAVA_HOME:-}" && -x /opt/homebrew/opt/openjdk@17/bin/java ]]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk@17
fi
if [[ -n "${JAVA_HOME:-}" ]]; then
  export PATH="$JAVA_HOME/bin:$PATH"
fi

if [[ -z "${ANDROID_HOME:-}" && -z "${ANDROID_SDK_ROOT:-}" ]]; then
  echo "Error: ANDROID_HOME or ANDROID_SDK_ROOT is not set." >&2
  exit 1
fi

if [[ -x "$ANDROID_DIR/gradlew" ]]; then
  GRADLE_CMD="$ANDROID_DIR/gradlew"
elif command -v gradle >/dev/null 2>&1; then
  GRADLE_CMD="gradle"
elif GRADLE_CMD="$(ls -d "$HOME"/.gradle/wrapper/dists/gradle-8.*-bin/*/gradle-*/bin/gradle 2>/dev/null | sort -V | tail -1)" && [[ -n "$GRADLE_CMD" ]]; then
  echo "Using $GRADLE_CMD"
else
  echo "Error: Neither android-companion/gradlew nor system 'gradle' was found in PATH." >&2
  exit 1
fi

mkdir -p "$DIST_DIR"
cd "$ANDROID_DIR"

echo "==> [1/4] Running pure-Kotlin unit tests (MotionPhotoCodec, TransferProtocol, StudioTrimPlan, LocalHttpServer)..."
"$GRADLE_CMD" testDebugUnitTest --no-daemon

# Android installs an update only when it is signed with the same key as the installed app, so the key is
# made once and kept outside the repository. Losing it means uninstalling the app before the next update.
if [[ -z "${LP_KEYSTORE_PATH:-}" ]]; then
  if command -v keytool >/dev/null 2>&1; then
    KEY_DIR="$HOME/.livephoto-studio"
    LOCAL_KEYSTORE="$KEY_DIR/android-release.jks"
    if [[ -f "$LOCAL_KEYSTORE" ]]; then
      echo "==> [2/4] Using the signing key in $LOCAL_KEYSTORE..."
    else
      echo "==> [2/4] Making a signing key in $LOCAL_KEYSTORE (keep a copy of it)..."
      mkdir -p "$KEY_DIR"
      chmod 700 "$KEY_DIR"
      keytool -genkeypair \
        -keystore "$LOCAL_KEYSTORE" \
        -storepass "livephotobridge" \
        -alias "livephotobridge" \
        -keypass "livephotobridge" \
        -keyalg RSA \
        -keysize 2048 \
        -validity 10000 \
        -dname "CN=LivePhoto Bridge, OU=LivePhoto Studio, O=LivePhoto Studio, L=Local, S=Local, C=US" >/dev/null 2>&1
      chmod 600 "$LOCAL_KEYSTORE"
    fi
    export LP_KEYSTORE_PATH="$LOCAL_KEYSTORE"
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
"$GRADLE_CMD" assembleRelease --no-daemon --warning-mode all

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
