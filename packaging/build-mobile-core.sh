#!/usr/bin/env bash
# Builds crates/livephoto-ffi, the Rust rules inside the phone apps, and the code that calls it.
#   source build-mobile-core.sh swift <target>   Swift code and a static library; sets CORE_DIR and CORE_LINK
#   bash build-mobile-core.sh kotlin             Kotlin code and a library for this computer, for the unit tests
#   bash build-mobile-core.sh android            libraries for phones
# Results are in target/mobile. The Android build calls the last two by itself.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

CORE_OUT="$PWD/target/mobile"
CORE_BUILD="${CARGO_TARGET_DIR:-$PWD/target}"
export CARGO_PROFILE_RELEASE_STRIP=debuginfo CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
# The network code is large and never the slow part. Our own crates, which look at pictures, stay fast.
SMALL=(--config 'profile.release.package."*".opt-level="s"' --config 'profile.release.package.sha2.opt-level=3')

# The code is written from a library for this computer, because the generator has to open it.
core_bindings() { # language, folder
  local host_library="liblivephoto_ffi.so"
  [[ "$(uname)" == Darwin ]] && host_library="liblivephoto_ffi.dylib"
  cargo build --locked -q -p livephoto-ffi --features bindgen
  mkdir -p "$2"
  "$CORE_BUILD/debug/uniffi-bindgen" generate --library "$CORE_BUILD/debug/$host_library" --language "$1" --no-format --out-dir "$2"
  CORE_HOST_LIBRARY="$CORE_BUILD/debug/$host_library"
}

case "${1:-}" in
  swift)
    CORE_DIR="$CORE_OUT/swift/$2"
    # The library and what livephoto-p2p needs from the system.
    CORE_LINK=("$CORE_DIR/liblivephoto_ffi.a" -framework SystemConfiguration -framework Security -framework Network -lresolv)
    core_bindings swift "$CORE_DIR"
    mv "$CORE_DIR/LivePhotoCoreFFI.modulemap" "$CORE_DIR/module.modulemap"
    rustup target add "$2" >/dev/null 2>&1 || true
    IPHONEOS_DEPLOYMENT_TARGET=16.0 cargo build --locked -q --release "${SMALL[@]}" -p livephoto-ffi --lib --target "$2"
    cp "$CORE_BUILD/$2/release/liblivephoto_ffi.a" "$CORE_DIR/"
    ;;
  kotlin)
    core_bindings kotlin "$CORE_OUT/kotlin"
    mkdir -p "$CORE_OUT/host"
    cp "$CORE_HOST_LIBRARY" "$CORE_OUT/host/"
    ;;
  android)
    SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
    # The newest one that is complete: a stopped download leaves an empty folder.
    TOOLS="$(ls -d "$SDK"/ndk/*/toolchains/llvm/prebuilt/*/bin 2>/dev/null | sort -V | tail -1)" || true
    [[ -z "${ANDROID_NDK_HOME:-}" ]] || TOOLS="$(ls -d "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin | head -1)"
    [[ -d "$TOOLS" ]] || { echo "Error: no Android NDK found in $SDK/ndk" >&2; exit 1; }
    # A shared library needs no names inside; the one for iPhone does.
    export CARGO_PROFILE_RELEASE_STRIP=symbols
    # Phones with Android 15 can use memory pages of 16 KB.
    export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
    # Rust target, folder in the app, name of the compiler. 26 is the oldest Android the app supports.
    while read -r target folder compiler; do
      rustup target add "$target" >/dev/null 2>&1 || true
      name="$(tr 'a-z-' 'A-Z_' <<<"$target")"
      export "CARGO_TARGET_${name}_LINKER=$TOOLS/${compiler}26-clang"
      # The encryption of livephoto-p2p has parts in C.
      export "CC_${target//-/_}=$TOOLS/${compiler}26-clang" "AR_${target//-/_}=$TOOLS/llvm-ar"
      cargo build --locked -q --release "${SMALL[@]}" -p livephoto-ffi --lib --target "$target"
      mkdir -p "$CORE_OUT/jniLibs/$folder"
      cp "$CORE_BUILD/$target/release/liblivephoto_ffi.so" "$CORE_OUT/jniLibs/$folder/"
    done <<'TARGETS'
aarch64-linux-android arm64-v8a aarch64-linux-android
armv7-linux-androideabi armeabi-v7a armv7a-linux-androideabi
x86_64-linux-android x86_64 x86_64-linux-android
TARGETS
    ;;
  *) echo "usage: build-mobile-core.sh swift <target> | kotlin | android" >&2; exit 1 ;;
esac
