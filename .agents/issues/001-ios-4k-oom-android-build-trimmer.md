# Issue #1: iOS 4K HDR Collage OOM, Android Build Fix & Trimmer UX

GitHub Issue: https://github.com/tch12345/livePhoto/issues/1  
Date: 2026-12-30

## 1. iOS 3-Video 4K HDR Collage OOM (2,159 MB → 163 MB)
- Observed on iPhone 17 Pro Max (`0.8.0`): app terminated silently during 3-video 4K collage export, leaving unfinished `tmp/lp-studio-*/paired.mov`.
- Catalyst peak memory measurement (`VideoStudioEngine.swift`):
  | Collage | Current | Half-size 4K read (`kCVPixelBufferWidthKey`/`HeightKey`) |
  |---|---:|---:|
  | 3× 4K SDR | 165 MB | 151 MB |
  | 3× 4K (1× 60 fps HLG) | 887 MB | 165 MB |
  | 3× 4K 60 fps HLG | **2,159 MB** | **163 MB** |
- **Action**:
  - Apply panel-aware `DecodePolicy` downsampling in `FrameSource` (keep full res when zoomed).
  - Check `os_proc_available_memory()` to step down under memory pressure.
  - Record active export marker and clean up leftover `tmp/lp-studio-*` / `lp-direction-*` on next launch (Jetsam kills bypass `defer`).
  - Keep `safePanelIndex`, `scale > 0.001`, and `kept.first` guards.

## 2. Android Compile Error (Broken Since `a484158`)
- `android-companion/.../studio/AdjustTools.kt:179`: unresolved `keyframeSec` (`StudioTrimPlan` uses `keyframeMs`). Fix to `plan.keyframeMs / 1000.0` (or `plan.keyframeOffsetSec`).

## 3. Shared `DecodePolicy` Spec Parity
- Add `DecodePolicy` cases to `spec/` so Rust (`crates/livephoto-core/src/memory.rs`), Swift, and Kotlin stay aligned.

## 4. iPhone Preview & Trimmer UX (`docs/user-improve.md`)
- `ClipTrimmer.swift`: remove 60 ms continuous `selectionChanged()` buzz; vibrate only on grab, limits, 1.5–3.0 s golden zone, and discrete nudges.
- Unify trimmer into one filmstrip bar without auto-recentering jump on release, with draggable cover handle.
- `StudioPlayer.swift`: align collage playback clock, respect `coverSec`, and note `preferredMaximumResolution` does not downscale local 4K files.
