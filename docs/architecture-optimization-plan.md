# Four-Platform Architecture & Engineering Optimization Plan

> **Scope**: Engineering, modularity, cross-platform parity, and CI hardening across **macOS**, **Windows**, **iOS/iPadOS**, and **Android**.  
> **Baseline**: `HEAD = 615ee11` (post-`v0.7.1`, with `spec/wallpaper-rules.json` 18/18 parity verified across platforms).  
> **Companion Docs**: [`v0.9-pro-polish-plan.md`](v0.9-pro-polish-plan.md) · [`archive/v0.8-competitor-parity.md`](archive/v0.8-competitor-parity.md).

---

## 1. Non-Negotiable Principle: Ship Every Feature Across All 4 Platforms Together

**Every native app (macOS, Windows, iOS/iPadOS, and Android) must be a complete, standalone LivePhoto Studio — never a stripped-down "companion" subset, and never macOS-first with other platforms deferred.**

- **One-pass 4-platform delivery**: Every new feature, conversion rule, or editing improvement MUST land across **macOS, Windows, iOS/iPadOS, and Android** in the same release cycle / PR before being considered done.
- All 4 platforms must deliver full feature parity across:
  - Lossless passthrough & dual-track high-res cover + Lock-Screen-safe video export
  - Automatic repeated-frame deduplication (`find_repeated_frames`) & HDR tone fidelity
  - Complete Studio editing: Timeline + Filmstrip thumbnails, Framing (zoom/pan, blur/black background, pro presets, Safe Area guides), bidirectional Motion / Speed Curve + Wake-Screen Preview, and 2–3 video Collage (Stacked Rows + Vertical Columns + per-panel independent framing)
  - Creative utilities: Mute Audio, Reverse / Boomerang loop, Live Photo unpack / custom cover swap / single-frame & GIF export, faithful source EXIF inheritance, and Batch conversion queue
  - Full Live Photo Audit (7-condition Lock Screen checklist + 9-flag official Apple audit)
  - Native saving & cross-device transfer (LAN Wi-Fi QR bidirectional transfer on all 4; plus each OS's native channels such as PhotoKit/AirDrop on Apple and Gallery/Bluetooth on Android/Windows)
- Only genuine OS-level impossibilities may differ (e.g., AirDrop/PhotoKit are Apple-only; Bluetooth OBEX is non-iOS).

---

## 2. Current Architecture Health

The core architecture is solid and cohesive:
- **Single source of truth for Lock Screen rules**: `spec/wallpaper-rules.json` is enforced by automated tests across Desktop Rust, iOS Swift (`18 clips checked, 0 differences`), Android Kotlin, and `ui/mock.js`.
- **Clean domain core**: `crates/livephoto-core` remains pure Rust with zero platform `unsafe` code (`wallpaper.rs`, `live_audit.rs`, `motion_photo.rs`, `storage.rs`).
- **Recent modularization wins**: `ui/styles/` (10 semantic CSS files), `src-tauri/src/transfer/` (7 submodules), `ios-companion/Sources/` (clean SwiftUI MVVM), and `crates/macos-bridge/swift/ClipAnalysis.swift`.

The remaining technical debt falls into two buckets:
1. **Five large monolithic files (> 1,100 lines)** that increase merge conflict risk and slow down multi-agent edits.
2. **Platform parity gaps** where macOS has capabilities (HEIC cover, repeated-frame deduplication) not yet mirrored on Windows, iOS, or Android.

---

## 3. Per-Platform Optimization Plan

### 3.1 Desktop Frontend (`ui/`)
- **Bottleneck**: `ui/app.js` (~3,400+ lines) holds state, IPC, Studio, Timeline, Framing, Collage, Live Audit, Library, Devices, LAN Transfer, and Settings in one IIFE.
- **Target Structure** (zero build step, native ES modules or ordered scripts compatible with `node --check` and `tests/i18n.test.mjs`):
  - `ui/js/state.js` — central state & DOM cache
  - `ui/js/ipc.js` — `invokeCommand`, Tauri detection, error formatting
  - `ui/js/studio.js` — video loading, playback, Lock Screen preview
  - `ui/js/timeline.js` — clip range & keyframe scrubbing
  - `ui/js/framing.js` — zoom/pan, presets, motion curve
  - `ui/js/collage.js` — multi-video collage slots, layout & per-panel framing
  - `ui/js/audit.js` — 7-condition checklist & Apple 9-flag Live Photo Check
  - `ui/js/library.js` — history list, thumbnails, re-edit
  - `ui/js/devices.js` — USB iPhone sync, iPhone video import, permission gate
  - `ui/js/transfer.js` — LAN QR send/receive
  - `ui/js/settings.js` — export folder, cache cleanup, language menu, shortcuts
  - `ui/app.js` — thin bootstrap entry point (≤ 150 lines)
- **Execution Rule**: Extract **one screen per commit** (behavior-preserving, never mixed with feature changes), verifying `node --test tests/*.test.mjs` and the real Tauri window after each step.

---

### 3.2 Desktop Tauri Shell (`src-tauri/`)
- **Bottleneck**: `src-tauri/src/commands.rs` (~1,365 lines) mixes video probing, conversion orchestration, device sync, history, settings, transfer, and blackbox tests.
- **Target Structure**:
  - `src-tauri/src/commands/mod.rs` (re-exports all `#[tauri::command]` items so `lib.rs` stays unchanged)
  - `video.rs`, `convert.rs`, `device.rs`, `history.rs`, `settings.rs`, `transfer.rs`, `tests.rs` (~150–250 lines each)
- **Execution Rule**: Split only when the working tree is clean and no concurrent feature work is touching `commands.rs`.

---

### 3.3 Windows (`crates/windows-bridge/` & Platform Contract)
- **Current Gaps vs. macOS**:
  1. Cover image is currently **JPEG** instead of native **HEIC** with HDR support.
  2. Automatic **repeated-frame deduplication** (`find_repeated_frames`) is macOS-only so far.
  3. `crates/windows-bridge/src/lib.rs` (~1,380 lines) bundles probing, FFmpeg filtergraphs, conversion, and tests in one file.
  4. `macos-bridge` and `windows-bridge` align implicitly via `src-tauri/src/platform.rs` re-exports rather than a compile-time contract.
- **Optimizations**:
  - Integrate native **HEIC** cover encoding on Windows (e.g., `libheif`) while preserving Apple MakerNote `"17"` and HDR tone fidelity.
  - Port repeated-frame detection/removal to `windows-bridge` so stuttering 54→60 fps sources are smoothed identically to macOS.
  - Split `crates/windows-bridge/src/lib.rs` into `probe.rs`, `convert.rs`, `edit.rs`, `device.rs`, and `tests.rs`.
  - Introduce a shared compile-time Rust trait/signature contract between `macos-bridge` and `windows-bridge` to prevent cross-OS drift before CI runs.

---

### 3.4 Standalone iOS / iPadOS App (`ios-companion/`)
- **Current State**: Clean SwiftUI MVVM (47 files), `spec/wallpaper-rules.json` 18/18 passing, finished Live Photo Check implemented, native PhotoKit saving and LAN transfer.
- **Required for Full Standalone Parity & Cleanliness**:
  - Port automatic **repeated-frame deduplication** so on-device exports match macOS smoothness on stuttering 54→60 fps videos.
  - Ensure complete Studio feature parity with Desktop: 2–3 video **Collage** (Stacked Rows + Vertical Columns + per-panel independent zoom/pan), **bidirectional Motion / Speed Curve** + Wake-Screen Preview, **Timeline Filmstrip**, **Mute Audio**, **Reverse / Boomerang**, **Live Photo unpack / custom cover swap / GIF export**, **faithful source EXIF inheritance**, and **Batch conversion queue**.
  - Split `ios-companion/Sources/Media/VideoStudioEngine.swift` (~1,166 lines) into focused Swift files (`VideoProber.swift`, `WallpaperRenderer.swift`, `LivePhotoPackager.swift`, `ClipMotionAnalyzer.swift`).
  - Keep `bash ios-companion/Tests/run.sh` and an iOS Simulator/build check running on every PR in `.github/workflows/ci.yml`.

---

### 3.5 Standalone Android App (`android-companion/`)
- **Current State**: Kotlin + Jetpack Compose (already modularized into `StudioPage.kt`, `StageCard.kt`, `StudioStage.kt`, `ClipTrimmer.kt`, `AdjustTools.kt`, `MotionPad.kt`, `Inspector.kt`), bidirectional Pixel XMP v2 + Samsung SEFT Motion Photo support, LAN transfer, HDR brightness, clip-start, and finished Live Photo Check complete.
- **Native Material 3 UI/UX Redesign (Fix "Off / Non-Native iOS Clone" Look)**:
  - **Replace hardcoded iOS 26 theme in `ui/theme/Theme.kt`**: Stop cloning iOS colors (`Color.Black` + `#1C1C1E`) and oversized iOS text styles (`17sp` body, `34sp` largeTitle in Roboto). Adopt genuine **Material 3** (`dynamicDarkColorScheme` / `dynamicLightColorScheme` on Android 12+ with a refined darkroom tonal fallback, standard Material 3 typography scale, and `surfaceContainerLow` / `surfaceContainer` / `surfaceContainerHigh` tonal depth).
  - **Native Android navigation & sheets**: Replace custom iOS-imitation chrome and desktop-style `DropdownMenu` pickers with Material 3 `TopAppBar`, `NavigationBar` (phones) / `NavigationRail` (tablets/foldables), `SingleChoiceSegmentedButtonRow`, standard M3 ripple/elevation feedback, and **`ModalBottomSheet`** for choosing Gallery vs. Files or export options.
  - **Cohesive media iconography**: Replace mismatched icons (`VideoCall`, `Cancel`, `WatchLater`) with photography/media-appropriate Material Rounded icons (`VideoLibrary` / `SwitchVideo`, `Close`, `History`, `AutoAwesomeMotion`).
- **Required for Full Standalone Parity**:
  - Ensure complete Studio feature parity with Desktop & iOS: automatic **repeated-frame deduplication**, 2–3 video **Collage** (Stacked Rows + Vertical Columns + per-panel independent zoom/pan), **bidirectional Motion / Speed Curve** + Wake-Screen Preview, **Timeline Filmstrip**, **Mute Audio**, **Reverse / Boomerang**, **Live Photo / Motion Photo unpack / custom cover swap / GIF export**, **faithful source EXIF inheritance**, and **Batch conversion queue**.
  - Extend `MotionPhotoCodec.kt` (and desktop `crates/livephoto-core/src/motion_photo.rs`) to support **Xiaomi, OPPO, and vivo** Live Photo / Motion Photo variants alongside Pixel XMP v2 and Samsung SEFT.
  - Keep `./gradlew test` enforced in `.github/workflows/ci.yml`.

---

## 4. Cross-Platform Hygiene & Refactoring Rules

1. **Commit Features First, Refactor Second**: Never combine behavior changes and file-splitting refactors in the same commit so `git bisect` and reverts stay trivial.
2. **Keep One Rules Source**: Any threshold change (duration, resolution, FPS, lead-in, motion) must update `spec/wallpaper-rules.json` first and pass parity tests on all 4 platforms.
3. **Repository Hygiene**: Keep stray `.DS_Store` files out of `crates/` and ensure `.gitignore` ignores them everywhere.
4. **Release Readiness**: Maintain reproducible builds (`Cargo.lock`), add macOS Developer ID signing + Apple Notarization + Universal (`arm64` + `x86_64`) `.dmg` before `v1.0`.

---

## 5. Verification Gate (Required After Every Refactor Phase)

```bash
swift .github/scripts/make-test-clip.swift /tmp/clip.mov
LP_BLACKBOX_VIDEO=/tmp/clip.mov cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
node --test tests/*.test.mjs
bash ios-companion/Tests/run.sh
```

For UI refactors, also verify the built app in the real macOS Tauri window (`bash packaging/build-dmg.sh --locked && open "dist/LivePhoto Studio.app"`).
