#!/usr/bin/env bash
# Compares the iPhone app's Lock Screen rules with spec/wallpaper-rules.json, on a Mac without a simulator.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
xcrun swiftc -parse-as-library -o "$OUT/check" \
  ios-companion/Sources/Models/WallpaperReadiness.swift \
  ios-companion/Sources/Models/L10n.swift \
  ios-companion/Sources/Models/SmoothMotion.swift \
  ios-companion/Sources/Models/ClipEdit.swift \
  ios-companion/Sources/Models/ClipTrim.swift \
  ios-companion/Sources/Models/FrameMotion.swift \
  ios-companion/Sources/Models/SourceInfo.swift \
  ios-companion/Sources/Models/BestMoment.swift \
  ios-companion/Sources/Models/Playback.swift \
  ios-companion/Sources/Models/UndoSteps.swift \
  ios-companion/Sources/Codec/AndroidBrands.swift \
  ios-companion/Tests/WallpaperRulesCheck.swift
"$OUT/check" spec/wallpaper-rules.json spec/adjustments.json spec/clip-repair.json spec/best-moment.json spec/android-brands.json
