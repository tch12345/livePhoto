# LivePhoto Studio v0.7 — Studio UX, Official Apple Settling Audit, Pro Framing & Bluetooth Feasibility

This document specifies the design, technical contracts, and honest platform boundaries for the v0.7 Studio upgrade across Windows, macOS, iOS/iPadOS, and Android.

---

## 1. Two-Tier Studio Workspace & Return-to-Home Flow

### Problem
- The Desktop Studio Inspector stacks Source Specs, Fit & Motion (sliders + 2D X-Y Pad + presets), Lock Screen Readiness, Auto-Adjust, Passthrough switch, Convert button, and Delivery cards inside one 296 px scrolling column, causing severe crowding.
- Once a video is loaded, the title bar only offers **Change Video** (`更换视频`), leaving no way to close the current video and return to the Empty Landing Screen (Dropzone + Wi-Fi Upload + iOS↔Android shortcuts).

### Solution
1. **Close Video button (`×` / `关闭视频`)** placed in the title bar beside **Change Video** (also triggered via `Cmd/Ctrl+W`), resetting `state.metadata = null`, stopping preview playback, and returning cleanly to the Landing Screen.
2. **Two-Tier Tabbed Inspector**:
   - **Header**: Compact Video Specs strip (Resolution / FPS / Codec / Size) + 2-segment Inspector tab switcher:
     - **Layer 1 — `Framing & Motion` (`画面与动画`)**: Pro Lock Screen Framing Presets, Zoom/Background controls, Settling slider, and the 2D (X/Y) Live Animation Pad + presets.
     - **Layer 2 — `Readiness & Export` (`检测与导出`)**: Pass/Risk/Fail verdict banner, Dual-Platform pills, Auto-Adjust summary, Readiness checklist, Passthrough switch, and Post-Export Delivery cards.
   - **Pinned Footer**: Compact live Pass/Risk/Fail status pill + primary **Create Live Photo** CTA always reachable regardless of active layer.

---

## 2. Full-Screen Inspection Overlay (`全屏检查`)

- Triggered via a dedicated **Full-Screen Inspect** toolbar button inside the Stage viewport (or keyboard shortcut `F`, exit via `Esc` or Close button).
- Displays an edge-to-edge dark inspection stage with:
  - Instant mode switch: **Original Full-Screen** vs **iPhone Lock Screen Full-Screen** (authentic Dynamic Island, live clock, flashlight/camera controls, and exact framing/blur backdrop).
  - Live `LIVE` animation playback with the active settling curve.
  - Toggleable **Apple Settling Audit HUD** showing the live Pass/Risk/Fail badge, resolution, fps, duration, and cover offset.
- Matching Full-Screen Inspection modal added on iOS/iPadOS (`fullScreenCover`) and Android (`Dialog` with `usePlatformDefaultWidth = false`).

---

## 3. Standalone Apple Official Live Photo Settling Effect Audit (`实况官方体检`)

### Motivation & Real iPadOS 27 Evidence
On iOS 17–27 / iPadOS 27, Lock Screen Live Wallpaper eligibility is evaluated by Apple's `mediaanalysisd` (`VCPSettlingEffectAnalyzer` + `FRC` Frame Rate Conversion) and reported by `PhotosPosterProvider` (`Neutrino`) as structured dictionary flags such as:
```text
attributes = {
    settlingEffectStatus = {
        settlingEffectInvalidTimeRange = 1;
    };
};
```

### Architecture
- **Pure-Rust Binary & Metadata Auditor** (`crates/livephoto-core/src/live_audit.rs`):
  - Reopens actual finished Live Photo files (`.pvt` bundle, or paired `.jpg`/`.heic` + `.mov`) and parses the real ISO BMFF / QuickTime atoms (`mvhd`, `trak`, `elst`, `mdta`/`keys`/`ilst`) and JPEG EXIF/MakerApple tag 17 directly — never guesses from UI settings.
- **Measured Frame & Motion Verification** (`crates/windows-bridge/src/lib.rs` + `src-tauri/src/commands.rs` `audit_live_photo`):
  - Combines the binary QuickTime/EXIF atom inspection with exact rational `ffprobe` packet PTS (`pts * time_base`) and FFmpeg grayscale motion smoothness scanning.
  - On macOS, reopens the binary atoms via `livephoto-core::live_audit` plus `macos-bridge::probe_video` (honestly reporting pixel motion scan as unmeasured when FFmpeg is absent).
- **Correction (28 December 2026):** the names were compared with Apple's code in macOS 27.3. Numbers 1, 2, 3, 4 and 8 are
  Apple's (2 is spelled `…OutOfBoundFailure`, 3 is `settlingEffectFRCGatingFailure`). Numbers 5, 6, 7 and 9 are not in it, so the app
  now calls them `appResolutionLimit`, `appDurationRange`, `appFrameRateRange` and `appCreationDate`. The limits are ours in every
  case. A low frame rate, a missing photo date and a cover between two frames only warn, as an iPhone's own photo has them.
  Collage export and the motion scan now work on the Mac too.
- **Flags Checked (`0` = Pass, `1` = Triggered Failure)**:
  1. `settlingEffectInvalidTimeRange` — Verifies `still-image-time` track `elst` range `[elst_start, elst_end)` strictly contains the exact cover frame PTS (`pts * time_base`) on the `mvhd` timescale (detects the exact +354 ns rounding defect).
  2. `settlingEffectLivePhotoKeyFrameTimeOutOfBound` — Verifies `still-image-time` lies inside `[0, movie_duration)` and matches an actual displayed frame.
  3. `settlingEffectFRCLeadInInsufficient` — Verifies ≥ 14 video frames precede `still-image-time` so all 13 `FRC` interpolation pairs (12 video→video + 1 video→still) complete.
  4. `settlingEffectMetadataIntegrityFailure` — Verifies all 3 QuickTime Lock Screen metadata entries (`content.identifier`, `still-image-time` + `live-photo-still-image-transform`, `live-photo-info`) exist in `.mov`, and verifies the still image's Apple `MakerNote` tag 17 UUID matches the `.mov` `content.identifier`.
  5. `settlingEffectResolutionGatingFailure` — (now `appResolutionLimit`) Verifies the longest side: 1920 for pictures narrower than 3:4, otherwise 2208 (`[FRC] High Quality Mode does not support resolution >= 4K`).
  6. `settlingEffectDurationGatingFailure` — Verifies `1.5s <= duration <= 3.0s`.
  7. `settlingEffectFPSGatingFailure` — Verifies `24 <= fps <= 60.5` and no excessive hidden negative-PTS pre-roll gap.
  8. `settlingEffectVideoQualityGatingFailure` — Flags excessive frozen frames (`frozen_ratio > 35%` or `max_frozen_run >= 12`) or hard scene-cut jump spikes (`>= 2`).
  9. `settlingEffectTimestampIntegrity` — Verifies valid non-zero `mvhd` creation timestamp (prevents iOS `30 Nov 1979` bug) and EXIF `DateTimeOriginal`.
- **Dedicated UI View (`Official Live Audit` / `实况官方体检`)**:
  - Accessible directly from the left Sidebar (`audit` view) AND via a quick "Official Audit" button on the Studio Export Result and every History card.
  - Lets users pick or drop ANY `.pvt` / `.mov` / `.jpg` / `.heic` Live Photo, shows every official flag (`= 0` green / `= 1` red) with raw measured values (`mvhd_timescale`, `elst_start_ticks`, `frame_pts_ticks`, `delta_ns`, `pre_cover_frames`, `asset_id`), and renders a copyable Apple-style `settlingEffectStatus = { ... }` diagnostic report.

---

## 4. Pro Landscape-to-Portrait iPhone Lock Screen Framing Styles

Inspired by pro wallpaper tools (**Vellum**, **intoLive**), all presets map cleanly onto our existing verified `ClipEdit` pipeline (`zoom`, `offset_x`, `offset_y`, `blurred_background`, `settle`) so live preview, Full-Screen Inspect, Windows FFmpeg `edit_filter`, and macOS `WallpaperEdit.swift` stay 100% pixel-identical without risking the core muxer:

| Preset | Parameters | Visual Purpose |
| --- | --- | --- |
| **Full Bleed** (`铺满居中`) | `zoom = 1.0`, `offset = (0, 0)` | Classic edge-to-edge vertical crop |
| **Vellum Blur** (`Vellum 氛围模糊`) | `zoom = fitZoom`, `offset = (0, 0)`, `blurredBackground = true` | Uncropped landscape video floating over soft darkened Gaussian ambient blur |
| **Clock-Safe** (`避让时钟美学`) | `zoom = fitZoom * 0.96`, `offset = (0, +0.09)`, `blurredBackground = true` | Shifts the landscape frame cleanly below the iOS Lock Screen clock (`09:41`) so the time floats cleanly over ambient blur without covering subjects |
| **Cinema Letterbox** (`电影宽银幕`) | `zoom = fitZoom`, `offset = (0, 0)`, `blurredBackground = false` | Pure OLED black top/bottom bars for dramatic wide-screen framing |
| **Hero Focus** (`主角微距放大`) | `zoom = 1.28`, `offset = (0, +0.03)`, `blurredBackground = true` | Subtle zoom-in that gives landscape clips stronger vertical presence |

---

## 5. Bluetooth Transfer Feasibility & Honest Implementation

### Technical Findings
| Direction | Feasibility | Technical Reason |
| --- | --- | --- |
| **Windows → Android** | **Supported (Native OBEX)** | Windows includes native Bluetooth File Transfer (`fsquirt.exe -send`). Android natively receives single-file Motion Photo `.jpg` (`MVIMG_*.jpg`) via Bluetooth OPP and plays motion in Gallery. |
| **Windows ↔ iPhone / iPad** | **Blocked by iOS / iPadOS** | Apple intentionally disables Classic Bluetooth OBEX/OPP/FTP file transfer on iOS/iPadOS. `CoreBluetooth` (BLE GATT) is designed for tiny telemetry packets (~50–150 KB/s practical throughput, throttled/killed in background) — transferring a 15–30 MB Live Photo takes 3–8 minutes and fails frequently. |
| **macOS ↔ iPhone / iPad** | **AirDrop (BLE + P2P Wi-Fi)** | Apple's AirDrop uses BLE *only* for proximity discovery, then switches to peer-to-peer Wi-Fi Direct for fast transfer. Already integrated via native macOS Share Sheet. |

### Implementation Scope
1. **Windows → Android Bluetooth Send (`send_via_bluetooth` command)**:
   - Packages the Motion Photo (`MVIMG_*.jpg`) cleanly into a temporary/exported file and launches Windows' native Bluetooth File Transfer wizard (`fsquirt.exe -send <path>`) in `spawn_blocking` so users can beam Motion Photos to Android phones even without Wi-Fi or a USB cable.
   - Surfaces a clear error code (`bluetooth_unsupported`) on macOS (where AirDrop/Wi-Fi QR are used) and clearly notes in the UI that Bluetooth send targets Android (while iPhone/iPad uses Wi-Fi QR or AirDrop due to Apple's iOS OBEX restriction).
2. **No fake iOS Bluetooth OBEX**: We never claim or stub broken Bluetooth file transfer for iPhone/iPad.

---

## 6. Verification Plan
- Pure-Rust unit tests for `live_audit.rs` covering:
  - Passing Live Photo (`settlingEffectInvalidTimeRange = 0`, all 9 flags = `0`, matching UUID)
  - Failing +354 ns `elst` offset (`settlingEffectInvalidTimeRange = 1`)
  - Missing `live-photo-info` or mismatched `asset_id` (`settlingEffectMetadataIntegrityFailure = 1`)
  - Too few pre-cover frames (`settlingEffectFRCLeadInInsufficient = 1`)
  - 1979 zero `mvhd` timestamp (`settlingEffectTimestampIntegrity = 1`)
- End-to-end real Live Photo audit test on Windows using `LP_BLACKBOX_VIDEO` (generate a real Live Photo with `convert_video_to_live_photo`, then run `audit_live_photo` on the finished files and assert ALL official Apple flags = `0`!).
- `node --test tests/i18n.test.mjs tests/qr.test.mjs`, `cargo clippy`, `cargo test`, hot-deploy Windows app, and verify all 4 platform builds on GitHub Actions.

---

## 7. v0.7.1 Update — Pro NLE Bottom Dock & 3-Video Lock Screen Collage

1. **Pro NLE Bottom Editing Dock**:
   - Moved **Lock Screen Framing Styles**, **3-Video Lock Screen Collage**, and the **2D (X/Y) Settling Curve Pad** out of the narrow 296 px right sidebar into a full-width, 3-tab bottom dock directly beneath the video preview stage (`Timeline` | `Lock Screen & 3-Video Collage` | `2D Settling Curve (X/Y)`).
   - The right Inspector now focuses exclusively on Source Specs, iOS Lock Screen Pass/Risk/Fail Readiness + Auto-Adjust, Passthrough, and Delivery / Official Apple Audit.
2. **3-Video Lock Screen Triptych Collage**:
   - Added `ClipEdit.collage_videos: Vec<String>` (up to 2 extra video paths stacked with the main video into a 2- or 3-panel vertical `884×1920` iPhone Lock Screen collage with even `12px` black cinema divider bars).
   - Live WYSIWYG 2/3-panel stacked preview in both Studio Stage and Full-Screen Inspect, with synchronized multi-`<video>` `LIVE` playback following the active settling curve.
   - Windows FFmpeg composer (`collage_filter` in `crates/windows-bridge/src/lib.rs`) loops shorter secondary clips (`-stream_loop -1`) so no panel drops frames early, skips single-video high-res cover overwrite so the stacked triptych still cover stays intact, and passes all 9 official Apple `VCPSettlingEffectAnalyzer` flags (`canEnableSettling: YES`).
3. **Typography, Spacing & Explicit 7-Condition iOS Lock Screen Checklist**:
   - Added Windows-native font fallbacks (`Segoe UI Variable`, `Segoe UI`, `Microsoft YaHei UI`, `Cascadia Mono`, `Consolas`) and widened Inspector (`320px`) with `white-space: nowrap` + `min-height` on pill/tab controls so text never wraps onto 2 lines or clips borders.
   - `wallpaper.rs` now always emits Resolution (`size`: `Pass` / `Fail`), and the Studio Verdict Card renders all **7 Apple iOS Lock Screen Gating Conditions** explicitly in one scannable matrix:
     1. Clip Duration (`1.5–3.0s`)
     2. Size (tall `≤ 1920`, others `≤ 2208`)
     3. Frame Rate (`24–60 fps`)
     4. FRC Lead-in (`≥ 14 frames`)
     5. Cover Frame Alignment (`still-image-time` / PTS)
     6. Motion Smoothness (no frozen runs / hard cuts)
     7. Lock Screen 3 Metadata Atoms (`content.identifier`, `still-image-time`, `live-photo-info`)
   - **Separate Target Screen Fit Section (`iPhone Portrait` vs `iPad Landscape`)**: Landscape orientation no longer penalizes Lock Screen motion score (`100/100 PASS`), no longer triggers false `RISK`, and is never forcibly cropped by Auto-adjust; added a dedicated Target Screen Fit card in the Inspector plus an **iPad Lock Screen** landscape preview mode alongside `Original` and `iPhone Lock Screen`.
   - **Zero Dock Layout Jumps**: Locked `.studio-stage-column` / `.studio-bottom-dock` with `min-width: 0; overflow: hidden;` and kept `#adjust-background-row` always mounted (`.is-disabled` when covered) so dragging Size never causes width jumps or clipping.
   - Recorded all UI/UX traps permanently in `.agents/rules/3-traps.md` for future agents.
