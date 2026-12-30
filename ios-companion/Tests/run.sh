#!/usr/bin/env bash
# Checks the iPhone app on top of the Rust core against the examples in spec/, on a Mac without a simulator.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
source packaging/build-mobile-core.sh swift aarch64-apple-darwin
xcrun swiftc -parse-as-library -I "$CORE_DIR" "$CORE_DIR/LivePhotoCore.swift" "$CORE_DIR/liblivephoto_ffi.a" -o "$OUT/check" \
  ios-companion/Sources/Models/WallpaperReadiness.swift \
  ios-companion/Sources/Models/L10n.swift \
  ios-companion/Sources/Models/ClipEdit.swift \
  ios-companion/Sources/Models/ClipTrim.swift \
  ios-companion/Sources/Models/FrameSchedule.swift \
  ios-companion/Sources/Models/SourceInfo.swift \
  ios-companion/Sources/Models/Playback.swift \
  ios-companion/Sources/Models/UndoSteps.swift \
  ios-companion/Sources/Models/PreviewPace.swift \
  ios-companion/Sources/Storage/ExportJournal.swift \
  ios-companion/Tests/WallpaperRulesCheck.swift
"$OUT/check" spec/wallpaper-rules.json spec/adjustments.json spec/clip-repair.json spec/best-moment.json spec/decode-policy.json
