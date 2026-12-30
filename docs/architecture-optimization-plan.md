# Four-Platform Architecture & Modularization Optimization Plan

> **Scope**: Engineering modularity, crash-resilience, cross-platform parity, and CI hardening across **macOS**, **Windows**, **iOS/iPadOS**, and **Android**.  
> **Baseline**: `HEAD = a484158` (post-`v0.8.1`, `spec/wallpaper-rules.json` 20/20 parity verified across platforms).  
> **Companion Docs**: [`rust-memory-core-plan.md`](rust-memory-core-plan.md) · [`v0.9-pro-polish-plan.md`](v0.9-pro-polish-plan.md) · [`archive/v0.8-competitor-parity.md`](archive/v0.8-competitor-parity.md).

---

## 1. Non-Negotiable Principle: Ship Every Feature Across All 4 Platforms Together

**Every native app (macOS, Windows, iOS/iPadOS, and Android) must be a complete, standalone LivePhoto Studio — never a stripped-down "companion" subset, and never macOS-first with other platforms deferred.**

- **One-pass 4-platform delivery**: Every new feature, conversion rule, or editing improvement MUST land across **macOS, Windows, iOS/iPadOS, and Android** in the same release cycle / PR before being considered done.
- Only genuine OS-level impossibilities may differ (e.g., AirDrop/PhotoKit are Apple-only; Bluetooth OBEX is non-iOS).

---

## 2. Current Architecture Health (Updated Post-v0.8.1)

### Completed Modularization Wins ✅
- **Desktop Frontend (`ui/`)**: Split the 4,858-line `ui/app.js` monolith into **10 focused modules** under `ui/modules/` (`state.js`, `collage.js`, `media.js`, `inspector.js`, `timeline.js`, `motion.js`, `export.js`, `audit.js`, `views.js`, `settings.js`, 287–650 lines each) + a slim 503-line `ui/app.js` bootstrapper, zero build step, verified by `node --test tests/*.test.mjs` (44/44) and headless Chrome CDP smoke tests.
- **Desktop Tauri Commands (`src-tauri/src/commands/`)**: Split `commands.rs` into `media.rs`, `convert.rs`, `devices.rs`, `transfer.rs`, `library.rs`, and `tests.rs`.
- **Windows FFmpeg Engine (`crates/windows-bridge/src/`)**: Split `lib.rs` into `probe.rs`, `edit.rs`, `quicktime_meta.rs`, and `tests.rs`.
- **Transfer & Styles**: `src-tauri/src/transfer/` (7 submodules), `ui/styles/` (11 semantic CSS files), and `crates/macos-bridge/swift/ClipAnalysis.swift` + `WallpaperEdit.swift`.
- **Single Source of Truth**: `spec/wallpaper-rules.json` is enforced across Desktop Rust, iOS Swift (`20 clips checked, 0 differences`), Android Kotlin, and `ui/mock.js`.
- **CI Hardening**: Upgraded GitHub Actions (`setup-java`, `setup-gradle`, `cache`) to Node 24 versions and added `ui/modules/*.js` syntax checks.

### Remaining Monolithic Bottlenecks (Only 4 Files > 1,000 Lines)

| Priority | File | Lines | Core Problem |
|---|---|---:|---|
| **P0** | `ios-companion/Sources/Media/VideoStudioEngine.swift` | 1,704 | Probing, preview extraction, lossless passthrough, HEVC re-encoding, verification, and collage decoding all live in one file |
| **P1** | `android-companion/app/src/main/kotlin/com/livephotostudio/bridge/ui/BridgeViewModel.kt` | 1,444 | LAN transfer, Studio timeline/edit/collage/preview, batch queue, photo tools, and history/export all live in one ViewModel |
| **P2** | `crates/macos-bridge/swift/LivePhotoBridge.swift` | 1,354 | C ABI helpers, probing, preview, lossless conversion, PhotoKit, AirDrop, ImageCaptureCore USB browser, and permissions all live together |
| **P3** | `ios-companion/Sources/ViewModels/StudioViewModel.swift` + `ios-companion/Sources/Views/StudioView.swift` | 1,072 + 841 | All iOS Studio state domains and view chrome are concentrated in two large files |

### Intentionally Kept Together (Do Not Over-Fragment)
- `crates/livephoto-core/src/wallpaper.rs` (1,038 lines): Single source of truth for Lock Screen rules (~450 lines logic + unit tests).
- `crates/livephoto-core/src/live_audit.rs` (995 lines), `crates/windows-bridge/src/quicktime_meta.rs` (906 lines), `crates/macos-bridge/swift/WallpaperEdit.swift` (906 lines): High-cohesion single-responsibility modules.
- `ui/index.html` (1,330 lines): Static HTML template kept single-file for zero-build simplicity.

---

## 3. Phased Modularization Execution Plan

Each phase is **behavior-preserving**, keeps target files within **250–500 lines**, and must pass its platform build & test gate before moving to the next phase.

### Phase 1: Split iOS Media Engine (`VideoStudioEngine.swift`: 1,704 → 5 files)

Directory: `ios-companion/Sources/Media/` (`packaging/build-ios-ipa.sh` compiles `Sources/**/*.swift` recursively, so no build script changes are required).

| Target File | ~Lines | Responsibility |
|---|---:|---|
| `VideoStudioEngine.swift` | ~380 | Protocol, result models, public API, `createLivePhoto` orchestration |
| `VideoStudioEngine+Probe.swift` | ~180 | `probeVideo`, `extractFramePreview`, metadata & thumbnail extraction |
| `VideoStudioEngine+Passthrough.swift` | ~270 | `writePassthroughPairedMovie` (zero-drop lossless remux path) |
| `VideoStudioEngine+Encode.swift` | ~470 | `writeEncodedPairedMovie` (single-pass HEVC, Motion Curve, Lock Fit, collage compositing) |
| `VideoStudioEngine+Verify.swift` | ~420 | `verifyPairedMovie`, `FrameSource`, `CollageVideo`, `LoopingSource` |

**Bonus Hygiene**:
- Resolve Swift 6 `@Sendable` capture warnings on `AVAssetWriterInput` / `AVAssetReaderTrackOutput` in the passthrough path.

---

### Phase 2: Split iOS Studio ViewModel & View (`1,072 + 841` → cohesive extensions)

#### `StudioViewModel` (`ios-companion/Sources/ViewModels/`)
| Target File | Responsibility |
|---|---|
| `StudioViewModel.swift` | `@Published` state, initialization, computed readiness & safe bounds (`safePanelIndex`) |
| `StudioViewModel+Framing.swift` | Framing, rotation/flip, 2–3 video collage add/remove, per-panel resting frame |
| `StudioViewModel+Timeline.swift` | Trim sliders, cover scrubbing, filmstrip, Best Moment search, Undo/Redo |
| `StudioViewModel+Playback.swift` | Motion curve, Lock Fit (`Off`/`All`/`Wake`), live playback & replay |
| `StudioViewModel+Export.swift` | One-tap `Fix for Lock Screen`, Live Photo export & PhotoKit save |

#### `StudioView` (`ios-companion/Sources/Views/`)
| Target File | Responsibility |
|---|---|
| `StudioView.swift` | Top-level responsive iPhone/iPad layout, sheets, lifecycle hooks |
| `StudioView+StageChrome.swift` | Preview mode switcher, Lock Screen clock/safe-area overlays, zoom & compare pill |
| `StudioView+Dock.swift` | Bottom tool dock (Timeline / Framing / Motion), quick actions & create CTA |

---

### Phase 3: Split Android `BridgeViewModel.kt` (1,444 → 4 files)

Directory: `android-companion/app/src/main/kotlin/com/livephotostudio/bridge/ui/`.  
Preserve the exact public `StateFlow<BridgeUiState>` and `onEvent(BridgeUiEvent)` contract so no Compose views or tests need signature changes.

| Target File | ~Lines | Responsibility |
|---|---:|---|
| `BridgeViewModel.kt` | ~320 | `_uiState` owner, `onEvent` dispatcher, coroutine scope lifecycle |
| `BridgeStudioController.kt` | ~480 | Video loading, trim/keyframe, undo/redo, filmstrip, preview playback, framing & collage |
| `BridgeTransferController.kt` | ~340 | Wi-Fi QR send/receive, transfer queue, external Share Sheet media ingest |
| `BridgeBatchAndToolsController.kt` | ~320 | Batch conversion queue, Live Photo/Motion Photo tools (cover swap, frames, GIF), history & export |

---

### Phase 4: Split macOS Swift Bridge (`LivePhotoBridge.swift`: 1,354 → 4 files)

Directory: `crates/macos-bridge/swift/` + update `crates/macos-bridge/build.rs` to compile the new `.swift` files alongside `WallpaperEdit.swift` and `ClipAnalysis.swift`.

| Target File | ~Lines | Responsibility |
|---|---:|---|
| `LivePhotoBridge.swift` | ~260 | C ABI helpers (`lp_free_string`, `jsonError`), `lp_probe_video`, `lp_extract_frame_preview` |
| `LivePhotoBridge+Convert.swift` | ~640 | Lossless video → Live Photo conversion, HEIC/MOV pairing, `verifyPairedMovie` |
| `LivePhotoBridge+Delivery.swift` | ~180 | PhotoKit import, AirDrop, Reveal in Finder, macOS permissions & System Settings deep-link |
| `LivePhotoBridge+DeviceBrowser.swift` | ~240 | `ImageCaptureCore` connected iPhone video browser & import |

---

### Phase 5: Android 1:1 iPhone Layout & Feature Parity + True Material 3 Redesign

**Goal**: Make `android-companion/` match `ios-companion/` **1:1 in layout hierarchy, information density, interactive polish, and every Studio capability**, while replacing all remaining hand-rolled iOS-imitation surfaces with **authentic Material 3** components.

#### 5.1 Replace Half-Migrated Custom Chrome with Native Material 3 Components
- **Theme & Typography (`ui/theme/Theme.kt`)**:
  - Use `MaterialTheme.colorScheme` (Material You dynamic color on Android 12+ with refined darkroom tonal fallback) and standard `MaterialTheme.typography` scale (`titleLarge`, `titleMedium`, `bodyMedium`, `labelLarge`) instead of custom iOS `Type.largeTitle`/`title2` wrappers.
  - Use Material 3 shape tokens (`RoundedCornerShape` 12dp/16dp/24dp/Full pill) and `surfaceContainerLowest` → `surfaceContainerHighest` elevation hierarchy instead of flat bordered boxes.
- **Core Controls (`ui/components/Controls.kt` & `Layout.kt`)**:
  - Replace custom `Box`-drawn buttons, sliders, toggles, and dropdown menus with genuine Material 3: `Button`, `FilledTonalButton`, `OutlinedButton`, `FilledTonalIconButton`, `Slider`, `Switch`, `SingleChoiceSegmentedButtonRow`, `FilterChip`, `ElevatedCard` / `Card(CardDefaults.cardColors(containerColor = surfaceContainerLow))`, and **`ModalBottomSheet`** for pickers, Audit details, and export/share sheets.
- **App Shell (`BridgeScreen.kt` & `StudioPage.kt`)**:
  - Adopt genuine `Scaffold` + `TopAppBar` (with Undo / Redo / More actions matching iPhone's top bar), edge-to-edge `WindowInsets`, `NavigationBar` on phones, and `NavigationRail` + two-pane split on tablets/foldables.

#### 5.2 1:1 Screen-by-Screen Parity with iPhone (`ios-companion/`)
| Screen / Section | 1:1 Parity Target (Matching iPhone) | Material 3 Treatment |
|---|---|---|
| **Empty Studio** | Hero card + primary "Choose Video" CTA + secondary "Import from Phone / Batch / Convert" actions | M3 `ElevatedCard` + pill `Button` + `FilledTonalButton` row + `ModalBottomSheet` for extra tools |
| **Stage Card** | Same aspect proportions, Phone / Full toggle, Lock Screen clock + Safe Area overlay, Compare pill, Fullscreen inspect, direct pinch/drag on collage panels | M3 `Surface(tonalElevation)` + `SingleChoiceSegmentedButtonRow` + `FilledTonalIconButton` HUD |
| **Studio Dock** | Same 3-tab structure (`Timeline` / `Framing` / `Motion`), filmstrip trimmer, collage slot strip with per-panel resting frame badge, interactive 2D draggable Motion Curve + Lock Fit (`Off`/`All`/`Wake`) + Target slider + Lock Fit inline note | M3 `SingleChoiceSegmentedButtonRow` + M3 `Slider` + M3 `FilterChip` presets + tonal `surfaceContainerHigh` curve well |
| **Readiness & Export** | Compact 1-line readiness status bar (tap to open full 10-check Audit sheet + one-tap `Fix for Lock Screen`) + sticky bottom primary CTA (`Create Live Photo`) | M3 `Surface` status strip + `ModalBottomSheet` Audit breakdown + full-width M3 pill `Button` |
| **Transfer / Recent / Batch** | Identical QR send/receive flow, recent history grid with photo tools (swap cover / frames / GIF / audit), and batch progress list | M3 `Card` grid + `LinearProgressIndicator` + `ModalBottomSheet` tool picker |

---

## 4. Additional Cross-Platform Stability & UX Polish

1. **Collage Crash Hardening (all apps changed, not yet confirmed on an iPhone; see [`rust-memory-core-plan.md`](rust-memory-core-plan.md))**:
   - Safe `safePanelIndex` bounds checks everywhere in `StudioViewModel` & `StudioStage` (no unchecked `panels[activePanel]` or `scale == 0` division).
   - Safe `kept.first` guard in `CollageVideo` frame deduplication.
   - A collage preview is one rendered movie instead of three 4K players.
2. **Lock Fit UX Clarity (All 4 Platforms)**:
   - Show a concise inline note under the Target slider whenever Lock Fit (`All` / `Wake`) is active explaining that faster playback when long-pressing in Photos is normal because iOS Lock Screen stretches the last 14 frames with optical-flow slow motion.
3. **Windows Parity Follow-Ups**:
   - Native HEIC cover encoding (`libheif`) + compile-time Rust trait contract shared between `macos-bridge` and `windows-bridge`.

---

## 5. Cross-Platform Refactoring Rules & Verification Gate

1. **Commit Features First, Refactor Second**: Never mix behavior changes and file-splitting refactors in the same commit so `git bisect` and reverts stay trivial.
2. **Keep One Rules Source**: Any Lock Screen threshold change updates `spec/wallpaper-rules.json` first and passes parity tests on all 4 platforms.
3. **Required Verification Gate After Every Phase**:
   ```bash
   swift .github/scripts/make-test-clip.swift /tmp/clip.mov
   LP_BLACKBOX_VIDEO=/tmp/clip.mov cargo test --workspace
   cargo clippy --workspace --all-targets -- -D warnings
   node --test tests/*.test.mjs
   bash ios-companion/Tests/run.sh
   bash packaging/build-ios-ipa.sh
   ```
   - Android changes (Phase 3) are verified by `tests/i18n.test.mjs` locally and `Android unit tests` in GitHub Actions CI.
   - macOS Swift bridge changes (Phase 4) must pass `LP_BLACKBOX_VIDEO=/tmp/clip.mov cargo test --workspace` with real end-to-end output verification.
