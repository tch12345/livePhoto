<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt="LivePhoto Studio"></p>

<p align="center">
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a>
</p>

# LivePhoto Studio

A **fully standalone, 4-platform (No PC Required)** Live Photo & Motion Photo studio and lossless cross-device transfer suite covering **macOS, Windows, iPhone / iPad, and Android phones / tablets**.

Every platform ships with **feature parity** for core editing: framing (zoom, pan, blurred/black backdrop), 2–3 video collages (rows or columns with per-panel framing), motion curves, playback direction (`Forward`, `Reverse`, `Bounce`), optional **Lock Fit** wake-window condensation, repeated-frame smoothing, audio waveforms, timeline zoom, safe-area guides, and batch conversion.

> **Verification note:** Core conversion, Lock Screen metadata, resolution/bitrate limits (including the 10 MB `frc-tmp` cap), and repeated-frame repair are verified on macOS, Windows PC, and real iPhone 17 Pro Max hardware. The newest `Lock Fit` (`All` / `Wake` 24 fps condensation) passes all Mac-side 10-flag Apple audit tests and is pending real-iPhone Lock Screen verification; Android on-device editing/transfer has not yet been tested on physical hardware.

> Downloads: get the latest `.dmg`, `.exe` / `.msi`, `.ipa`, and `.apk` builds from [GitHub Releases](https://github.com/tch12345/livePhoto/releases).

## Video Walkthrough

<p align="center">
  <a href="docs/media/tutorial.mp4">
    <img src="docs/media/tutorial-poster.jpg" width="880" alt="Watch LivePhoto Studio Video Walkthrough (1080p MP4)">
  </a>
</p>

<p align="center">
  <sub>Click the preview above to watch the 1080p walkthrough video (<code>docs/media/tutorial.mp4</code>) — or see the step-by-step usage cases below.</sub>
</p>

## Usage Cases (Step-by-Step)

1. **Case 1 · Standard Lossless Live Photo (Photos & Sharing)**
   - Drop any `.mp4` / `.mov` into **Studio** → scrub **Timeline** (`1.5–3.0s`) and pick the gold **Main frame** → keep **Lock Fit = `Off`** → click **Create Live Photo** (0 dropped frames, original audio & quality preserved).
2. **Case 2 · Dramatic iPhone Lock Screen Wallpaper from a 3–15s Clip**
   - Switch stage preview to **Phone** → open **Motion** → choose **Lock Fit = `All`** (condenses up to 15s into your `1.5–3.0s` target at 24 fps for the widest `0.58s` Lock Screen window) or **`Wake`** (packs start-to-cover + your curve directly into the yellow wake band) → press **LIVE** to preview the exact Lock Screen wake animation → if the speed badge turns yellow/red (`> 4× / 8×`), click **Fix for Lock Screen** → click **Create Live Photo** → send via **PhotoKit / AirDrop / QR**.
3. **Case 3 · Multi-Video Lock Screen Collage**
   - Open **Framing** → expand **Collage** → add 1–2 extra videos (`Rows` or `Columns`) → zoom & pan each panel independently → click **Create Live Photo**.
4. **Case 4 · iPhone ↔ Android Zero-PC Lossless Transfer**
   - On iPhone, open **Transfer → Send to Android** (shows a LAN QR code) → scan with the Android app (or browser) to save a native Samsung SEFT + Google XMP `MVIMG_*.jpg`. Reverse direction works the same way via Android's system Share Sheet.

## Screenshots

| Studio Timeline & 4K Lock Screen Check | iPhone Lock Screen Preview & Lock Fit |
|---|---|
| ![Studio Timeline](docs/media/studio-timeline.jpg) | ![iPhone Lock Screen Preview](docs/media/studio-lockscreen.jpg) |

| 2D Motion Curve, Direction & Lock Fit | Framing Styles & Multi-Video Collage |
|---|---|
| ![Motion Curve & Lock Fit](docs/media/studio-motion.jpg) | ![Framing & Collage](docs/media/studio-collage.jpg) |

---

## 4 Standalone Apps

| Platform | App & Installer | Tech Stack | Highlights |
|---|---|---|---|
| **macOS** | `LivePhoto Studio` (`LivePhoto-Studio-arm64.dmg`) | Rust + Tauri v2 + native Swift (`AVFoundation`, `ImageIO`, `PhotoKit`) | Lossless 0-dropped-frame passthrough, 4K/24MP covers, 10-flag Lock Screen audit, PhotoKit / AirDrop / Wi-Fi QR transfer, iOS ↔ Android conversion |
| **Windows** | `LivePhoto Studio` (`-setup.exe` / `.msi`) | Rust + Tauri v2 + **bundled FFmpeg 9.1** | Full Studio parity with macOS, LAN QR transfer, ADB USB push to Android Gallery, iCloud for Windows export, iOS ↔ Android conversion |
| **iPhone & iPad** | `LivePhoto Studio` (`LivePhoto-Receiver-ios.ipa`) | Native SwiftUI + `AVFoundation` + `ImageIO` + `Network` + `PhotoKit` | **Zero-PC standalone Studio** (Photos/Files → Lock Screen preview → direct save to Photos) + **iPhone ↔ Android Wi-Fi/Hotspot QR transfer** + **iPadOS Split View / 4-orientation layout** |
| **Android Phone & Tablet** | `LivePhoto Studio` (`LivePhoto-Bridge-android.apk`) | Native Kotlin + Jetpack Compose (**Material 3**) + CameraX + ZXing + `MediaExtractor`/`MediaMuxer`/`MediaCodec` (**zero Google Play dependencies**) | **Zero-PC standalone Studio** (Samsung SEFT + Google XMP Motion Photo) + system Share Sheet intake + bidirectional QR transfer + **tablet/foldable `NavigationRail`** |

---

## Key Features

### 1. Apple-Native Spec: Lossless Passthrough + High-Res Cover + iOS 17+ Lock Screen Compliance
- **Lossless Passthrough Remux**: H.264 / HEVC streams are copied untouched when no visual/speed edit is needed (`AVAssetReader` + `AVAssetWriter` with `outputSettings: nil` on Apple platforms; FFmpeg `-c copy` on Windows) — **0 dropped frames, 100% original quality**.
- **Measured iPhone Lock Screen Limits** (verified on iPhone 17 Pro Max):
  - **Shape-aware resolution limits**: narrow portrait (`< 3:4`, e.g. `9:16`) capped at **1920 px** (`1080×1920`); `3:4`, square, and landscape capped at **2208 px** (`1656×2208`, `2208×1242`) — while the paired still cover retains full source resolution (4K / 12MP / 24MP / 48MP).
  - **10 MB `frc-tmp` bitrate safety**: encoded clips target `24 Mbit/s` with a `30 Mbit/s` hard `DataRateLimits` cap so iOS's generated `frc-tmp` movie stays safely below Apple's `10,485,760`-byte memory limit.
  - **All 3 Lock Screen metadata atoms**: shared Apple MakerNote `MakerApple["17"]` asset UUID on the still cover; `com.apple.quicktime.content.identifier`, exact-rational `com.apple.quicktime.still-image-time`, `live-photo-still-image-transform`, and per-frame v3 `live-photo-info` (`dims` + `cfgv`) on the `.mov`; plus Finder/AirDrop-ready `.pvt` bundles.
- **Optional `Lock Fit` (`Off` / `All` / `Wake`) + Honest Lock Screen Preview**:
  - **Off (default)**: untouched regular Live Photo (original speed, audio, and 1.5–3.0s length).
  - **All**: condenses up to **15s** of video into a user-chosen **1.5–3.0s** target (default **2.3s**, matching iOS's `2.27s` `frc-tmp` window) at **24 fps** (exact `25` ticks/frame on Apple's 600 Hz clock, maximizing the 14-frame Lock Screen wake window to `0.583s`).
  - **Wake**: packs your selected span (start to cover, preserving your Ease In / Ease Out / Smooth S curve) directly into the yellow 14-frame Lock Screen wake window.
  - **Speed Safety Guard (`4×` / `8×`) & One-Click Fix**: warns above `4×` and blocks above `8×` with a one-click **Fix for Lock Screen** action so you don't unknowingly export an overly fast clip that iOS may refuse.
  - **Honest Dual Preview**: **Original** plays the full clip (as in Photos); **Phone / Lock Screen** plays only the yellow ~14-frame wake window from a cached 960px render (smooth, zero 4K stutter/artifacts, exact WYSIWYG).
- **Pro Studio & Audit Tools**:
  - Audio waveform strip, timeline zoom (`1×/2×/4×`), hover-frame PiP, hold-to-compare original, Lock Screen safe-area guides, repeated-frame auto-repair, 2–3 video collages, batch queue with live progress, 10-flag Lock Screen Check with paired still+motion cards, and a desktop CLI (`livephoto convert` / `livephoto check`).

### 2. Universal Android Motion Photo (Samsung SEFT + Google XMP)
- Writes both container standards in a single `.jpg` so every major Android gallery plays motion natively:
  - **Samsung One UI Gallery SEFT trailer**: `MotionPhoto_Data` (`00 00 30 0A`) + `MotionPhoto_Version="mpv3"` (`00 00 31 0A`) + `SEFH` (v107) + `SEFT`.
  - **Google Motion Photo 1.0 + legacy XMP**: `GCamera:MotionPhoto="1"`, `Container:Directory` (`Primary` `Item:Padding="24"`, `MotionPhoto` `video/mp4`), and `GCamera:MicroVideoOffset`, plus brand marks for Xiaomi, OPPO, and vivo.
- Automatically strips secondary iOS MPF HDR Gain Map JPEGs and ensures a clean ISO `.mp4` (`moov` atom first, never `ftypqt`).

### 3. Zero-PC & Desktop Cross-Device Transfer Matrix

| Direction | Recommended Flow | PC Required? |
|---|---|---|
| **iPhone / iPad Live Photo → Android Motion Photo** | Open Transfer → Send Live Photo on iOS (shows QR) → scan with Android app or browser to save `MVIMG_*.jpg` | No (same Wi-Fi or Personal Hotspot) |
| **Android Motion Photo → iPhone / iPad Live Photo** | Open Receive on iOS (shows QR) → Share from Android Gallery → LivePhoto Studio → iOS assembles Lock-Screen-ready Live Photo directly into Photos | No |
| **Any device → any device, on any network** | Transfer → **Anywhere** → scan or paste the one-time code → compare six digits. A remembered device needs neither next time: pick it by name, and its open app asks to accept. Up to 50 items at once. End-to-end encrypted; a relay that cannot read the data helps when no direct connection is possible. New, hardly tried between two real devices ([details](docs/p2p-transfer-plan.md)) | No (both need internet) |
| **Local Video → Live / Motion Photo** | Open Studio directly on macOS, Windows, iPhone, iPad, or Android | No |
| **macOS / Windows ↔ Phone** | One-click LAN QR send/receive, desktop iOS ↔ Android file converter, Windows ADB USB push, macOS PhotoKit / AirDrop | Optional |

---

## Architecture

```text
livePhoto/
├── Cargo.toml                  # Rust Workspace root
├── spec/                       # Shared JSON test specs verified across Rust, iOS, and Android
│   ├── wallpaper-rules.json    # Lock Screen resolution, fps, bitrate & duration limits
│   ├── adjustments.json        # Framing, collage, motion curves, playback & fit_wake math
│   ├── clip-repair.json        # Repeated-frame repair & small-video smoothing vectors
│   ├── best-moment.json        # Auto-highlight selection vectors
│   └── android-brands.json     # Android Motion Photo brand mark bytes
├── crates/
│   ├── livephoto-core/         # Pure Rust: models, wallpaper rules, Motion Photo codec, audit, storage
│   ├── livephoto-ffi/          # The same rules for the iPhone and Android apps (UniFFI)
│   ├── macos-bridge/           # Rust <-> Swift FFI (AVFoundation / ImageIO / PhotoKit / AirDrop)
│   ├── windows-bridge/         # Windows FFmpeg conversion, Apple MakerNote EXIF & QuickTime atoms
│   └── device-sync/            # macOS / Windows USB iPhone detection & transfer
├── src-tauri/                  # Tauri v2 shell (commands, LAN HTTP transfer, ADB push, CLI)
├── ui/                         # Zero-build desktop UI (HTML / CSS / ES2022 / SVG QR / EN + zh-CN i18n)
├── ios-companion/              # Standalone iPhone & iPad SwiftUI app (Clean/MVVM)
├── android-companion/          # Standalone Android Kotlin + Compose Material 3 app (zero GMS)
├── packaging/                  # macOS .dmg, Windows .exe/.msi, iOS .ipa, Android .apk build scripts
├── tests/                      # Node tests for i18n parity/length and QR matrix
└── docs/                       # i18n guide, roadmap & archived design specs
```

---

## Build & Test

### macOS (`.dmg`)
Requirements: macOS 13.0+ (Apple Silicon), Rust toolchain, Xcode Command Line Tools.
```bash
swift .github/scripts/make-test-clip.swift /tmp/clip.mov
LP_BLACKBOX_VIDEO=/tmp/clip.mov cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
node --test tests/*.test.mjs
bash ios-companion/Tests/run.sh
bash packaging/build-dmg.sh --locked
```

### Windows (`.exe` / `.msi`, bundled FFmpeg)
Requirements: Windows 10/11 x64, Rust toolchain, Visual Studio Build Tools, Tauri CLI v2.
```powershell
cargo clippy --locked --workspace --exclude macos-bridge --all-targets -- -D warnings
cargo test --locked --workspace --exclude macos-bridge
node --test tests/*.test.mjs
./packaging/build-windows.ps1
```

### iPhone & iPad (`.ipa`)
Requirements: macOS + Xcode Command Line Tools (iPhoneOS SDK, iOS/iPadOS 16.0+).
```bash
bash packaging/build-ios-ipa.sh
```
See [`ios-companion/README.md`](ios-companion/README.md).

### Android Phone & Tablet (`.apk`)
Requirements: JDK 17, Android SDK (API 35) with an NDK, Rust toolchain, Gradle 8.13+.
```bash
bash packaging/build-android-apk.sh
```
See [`android-companion/README.md`](android-companion/README.md).

---

## References & Acknowledgments

We gratefully acknowledge the following open-source projects, technical articles, and specifications that informed our research, compatibility rules, and UX design:

### Open-Source Projects Studied
- **[sysyqy/livephoto](https://github.com/sysyqy/livephoto)** — Reference for cross-platform Live Photo conversion workflows and feature benchmarking.
- **[LengxiQwQ/live-photo-box](https://github.com/LengxiQwQ/live-photo-box)** — Inspiration for Studio UI ergonomics, media inspection layout, and Live Photo tooling workflows.

### iOS 17+ Lock Screen Live Wallpaper Research
- **[intoLive — Why does my Live Wallpaper last only 1–2 seconds?](https://intolive.zendesk.com/hc/en-us/articles/50128236187289-Why-does-my-Live-Wallpaper-last-only-1-2-seconds)** — Documentation on iOS 17+ Lock Screen Live Wallpaper 1–2 second wake-animation policy.
- **[MakeLivePhoto — How to Fix "Motion Not Available" for Live Wallpapers on iPhone](https://makelivephoto.com/blog/motion-not-available-live-wallpaper-fix)** — Practical troubleshooting guide for iOS Lock Screen Live Photo compatibility.
- **[iScreen — Dynamic vs Live vs Animated Wallpaper on iPhone](https://www.iscreenapp.com/blog/dynamic-vs-live-wallpaper-iphone)** — Overview of iOS Dynamic, Live, and Animated wallpaper playback behavior.
- **[WidgetClub — \[iOS\] Live Wallpaper Does Not Work Properly FAQ](https://widget-club.com/help/ios17_live_wallpaper_faq)** — Reference on iOS Lock Screen playback duration limits (0.7–2s) and motion requirements.

### Platform Specifications & Third-Party Libraries
- **Apple Developer Documentation** — `AVFoundation`, `ImageIO`, `PhotoKit`, and the QuickTime File Format (`com.apple.quicktime.*` Live Photo metadata).
- **Google Motion Photo 1.0 XMP Specification** & **Samsung SEFT (`MotionPhoto_Data` / `SEFH` / `SEFT`)** — Android Motion Photo container interoperability.
- **Tauri v2**, **Rust**, **Jetpack Compose Material 3**, **CameraX**, **ZXing**, and **FFmpeg** (GPLv3, bundled in Windows installer).

---

## License
- This project is released under a **Non-Commercial Share-Alike License** — see [`LICENSE`](LICENSE):
  - **Free for personal & learning use** (no attribution required);
  - **Must Stay Open-Source**: any modified or redistributed derivative work must remain publicly open-source under the same terms;
  - **No Commercial Use**: commercial use, reselling, or closed-source monetization is prohibited without written permission from the author.
- FFmpeg 9.1 bundled inside the Windows installer as a separate executable remains licensed under **GPLv3**; see [`docs/archive/windows-ffmpeg-bundling.md`](docs/archive/windows-ffmpeg-bundling.md) for source and compliance details.
