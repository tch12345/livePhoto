# LivePhoto Studio for iPhone & iPad (v0.6.0)

A 100% standalone, computer-optional, zero-dependency SwiftUI iOS/iPadOS 16+ app combining an **on-device Video → Lock Screen Live Photo Studio** with a **4-mode Cross-Platform Live Photo Transfer Hub**.

Built natively for both **iPhone** (`TabView`) and **iPad** (`NavigationSplitView`, two-column Studio workspace, full 4-orientation Split View / Slide Over / Stage Manager support via `horizontalSizeClass`).

---

## 1. Standalone Studio (Video → Lock Screen Live Photo, Zero PC Needed)

1. Open **工作台 Studio** and pick any video from **Photos** (`PHPickerViewController`) or **Files / iCloud Drive / iPad USB-C Drives** (`UIDocumentPickerViewController`).
2. Inspect the live stage in **Original (原画)** or **Lock Screen Preview (锁屏预览)** with authentic iOS/iPadOS clock & quick-action chrome.
3. Scrub **Start (起点)**, **Duration (时长)** (with live `1.5–3.0s 黄金锁屏时长` guidance), and **Cover Frame (封面帧)**.
4. Adjust it like in the desktop app (tested against `spec/adjustments.json`):
   - **Framing**: drag and pinch the picture, fill the screen or show the whole video on a blurred or black background
   - **Collage**: up to 3 videos, stacked or side by side, each with its own size and position
   - **Motion**: Linear, Fast Start, Fast End or Smooth, with a strength; the preview wakes from black and plays it, once or in a loop
5. Review the **Lock Screen Readiness Inspector** (exact parity with desktop `crates/livephoto-core/src/wallpaper.rs`):
   - Duration sweet spot: `1.5s–3.0s` ideal (`pass`), `1.0s–3.5s` (`warn`), otherwise `fail`
   - Frame rate: `24–60.5 fps` ideal; `<24 fps` normalizes to `30 fps`, `>60.5 fps` normalizes to `60 fps`
   - Lock Screen size cap: 1920 for tall pictures, 2208 for others (even-rounded aspect-preserving scale when larger, while the still cover stays at full original resolution)
   - Keyframe alignment inside `[start, start + duration]`
   - Portrait vs. Landscape framing guidance
   - One-tap **Auto-Adjust for Lock Screen (一键自动适配锁屏)** with transparent before → after change list
   - **Find Best Moment** (videos over 3.5 s): looks through the first minute (`spec/best-moment.json`)
   - **Remove sound** (only for a video with sound) and **Keep date and place** (only when the video names a valid one)
6. Tap **Create & Save Live Photo (生成并存入相册)**:
   - Writes full-resolution HEIC/JPEG cover still with Apple `MakerApple["17"] = assetId`
   - Losslessly passes through H.264/HEVC streams untouched when compatible, or performs a single-pass Rec. 709 high-bitrate HEVC encode when Lock Screen size/FPS adaptation is needed
   - Injects **all 3 Apple Lock Screen metadata entries** (`com.apple.quicktime.content.identifier`, `still-image-time` + `live-photo-still-image-transform`, and per-frame `live-photo-info`)
   - Reopens and verifies the finalized `.mov` (metadata presence + real frame count) before saving natively into Photos via `PHAssetCreationRequest`
   - Caches the finished pair in `Application Support/LivePhotoStudio/RecentMedia/` so you can immediately tap **发给安卓 (QR) / Send to Android** without re-exporting from Photos!

---

**Rotate and flip** (under Framing) turn the video, in a collage the selected one; it is encoded once and keeps its sound.

**Undo and Redo** cover trimming, the main frame, framing, collage, motion and "Keep original video" (⌘Z and ⇧⌘Z on a keyboard).

**Direction** (under Motion): forward, reverse or bounce. The last two are encoded once and have no sound.

**Several videos…** converts a whole selection one after another with the choices a newly opened video starts with. Each video is copied only when it is its turn, and the results are added to Photos together at the end.

---

## 2. Direct iPhone/iPad ↔ Android Live Photo Bridge (No PC, No Android App)

Works completely offline over the **same Wi-Fi** or **Personal Hotspot** (`bridge100`):

- **iPhone/iPad Live Photo → Android Motion Photo**: Extracts unmodified `.HEIC`/`.JPG` + `.MOV`, encodes a clean single-stream full-res JPEG (no trailing HDR Gain Map), remuxes to a clean ISO `.MP4`, assembles a dual-compatible Google XMP v2/v1 + Samsung SEFT (`MotionPhoto_Data` + `MotionPhoto_Version="mpv3"` + `SEFH`/`SEFT`) `MVIMG_*.jpg`, and serves a QR download page.
- **Android Motion Photo → iPhone/iPad Live Photo**: Hosts an on-device HTTP upload server with QR code. Splits Pixel / Samsung / Xiaomi / OPPO / vivo Motion Photos (or short videos), writes paired HEIC + QuickTime `.mov` with all 3 Lock Screen metadata entries, and saves natively to Photos.

## 3. PC ↔ iPhone/iPad Two-Way Bridge (LivePhoto Studio)

- **PC → iPhone/iPad**: Scan LivePhoto Studio's Wi-Fi QR (or open `livephotostudio://import?manifest=...` deep link, which automatically opens the Transfer tab) to save paired `.heic` + `.mov` losslessly into Photos via PhotoKit.
- **iPhone/iPad → PC**: Scan the PC Upload QR to transfer unmodified `.HEIC` + `.MOV` pairs wirelessly.

## 4. Recent Library (最近)

Atomically persists recent Studio creations and Android/PC imports in `Application Support/LivePhotoStudio/recent.json` (preserving damaged files as `recent.damaged-*.json` instead of overwriting them), with one-tap Android QR re-sharing and swipe-to-delete. The menu of an entry adds it to Photos again, shares it as a GIF, as single pictures or as photo and video, and makes a copy with another cover.

---

## Architecture & Source Layout

No third-party Swift packages. The Lock Screen rules, the framing and timing maths, the audit, the Android Motion Photo files, uneven motion, the best moment and the read size come from Rust (`crates/livephoto-ffi`, built by `packaging/build-ios-ipa.sh`); everything else is pure Apple iOS/iPadOS 16+ frameworks (`SwiftUI`, `UIKit`, `AVFoundation`, `CoreGraphics`, `CoreImage`, `CoreMedia`, `CoreVideo`, `ImageIO`, `UniformTypeIdentifiers`, `Network`, `Photos`, `PhotosUI`, `Darwin`):

```text
ios-companion/
├── Info.plist                             # v0.6.0, DisplayName "LivePhoto Studio", full iPad multitasking & orientations
├── README.md
└── Sources/
    ├── App/
    │   └── LivePhotoReceiverApp.swift     # @main entry point, ViewModels/Store wiring & deep-link (.onOpenURL)
    ├── Models/
    │   ├── BridgeModels.swift             # Transfer models, manifest, active session & CompanionError
    │   ├── Playback.swift                 # Direction of the clip and the order of its frames
    │   ├── FrameSchedule.swift            # New times for the frames when repeated ones are left out
    │   ├── PreviewPace.swift              # Which moment is on screen when, while the preview plays
    │   ├── SourceInfo.swift               # Date, place and camera of the video: what counts as known
    │   ├── ClipEdit.swift                 # What the user changed; the maths is in the Rust core
    │   └── WallpaperReadiness.swift       # Words for the answers of the Rust core & AutoAdjustPlan
    ├── Storage/
    │   ├── ExportJournal.swift            # Tells the user after iOS closed the app during an export
    │   └── RecentStore.swift              # Atomic recent.json persistence & cached Live Photo pairs
    ├── Media/
    │   ├── ImageEncoder.swift             # Clean single-stream JPEG, thumbnails & MakerApple["17"]
    │   ├── SourceInfoFiles.swift          # Reads them and writes EXIF, GPS and QuickTime items
    │   ├── MomentScanner.swift            # Reads the first minute in small gray pictures for the best moment (Rust)
    │   ├── LivePhotoTools.swift           # GIF, single pictures, files to share, another cover
    │   ├── PhotosSaver.swift              # Adds a finished pair to Photos with its date and place
    │   ├── Filmstrip.swift                # Small pictures of the whole video for the trimmer
    │   ├── LockScreenMetadata.swift       # QuickTime content ID, still-image-time & per-frame live-photo-info
    │   ├── VideoStudioEngine.swift        # On-device probe, preview, passthrough/HEVC Lock Screen creator & verifier
    │   ├── LivePhotoAssembler.swift       # Android Motion Photo -> iOS Live Photo remuxer & PhotoKit save
    │   └── LivePhotoExporter.swift        # PHAssetResourceManager export & clean ISO MP4 remuxer
    ├── Network/
    │   ├── NetworkInterfaces.swift        # Darwin getifaddrs Wi-Fi (en0) / Hotspot (bridge100) discovery
    │   ├── BridgeHTMLTemplates.swift      # Self-contained mobile HTML/CSS/JS download & upload pages
    │   ├── HTTPConnectionHandler.swift    # Streaming HTTP/1.1 download & upload connection handler
    │   ├── LocalHTTPServer.swift          # Network.framework NWListener server & connection lifecycle
    │   └── PCBridgeClient.swift           # PC <-> iPhone/iPad manifest download & unmodified pair upload
    ├── ViewModels/
    │   ├── BatchQueue.swift               # Several videos, one after the other
    │   ├── StudioPlayer.swift             # Preview playback: wake-up, curve speed, loop
    │   ├── StudioViewModel.swift          # @MainActor ObservableObject Studio workspace state machine
    │   └── BridgeViewModel.swift          # @MainActor ObservableObject 4-mode Transfer + local-pair handoff
    └── Views/
        ├── RootShellView.swift            # Size-class adaptive NavigationSplitView (iPad) / TabView (iPhone)
        ├── StudioStage.swift              # The picture on the stage, with drag and pinch
        ├── StudioAdjustViews.swift        # Framing and Motion tabs
        ├── StudioView.swift               # Two-column (regular) / vertical (compact) Studio stage & trimmer
        ├── StudioInspectorView.swift      # Result, Lock Screen checks (passed ones folded), Create bar with the verdict
        ├── RecentToolViews.swift          # Share sheet and the page for another cover
        ├── BatchView.swift                # The list of several videos
        ├── QuietViews.swift               # "?" help button and the shared card style
        ├── RecentView.swift               # Recent creations & imports with quick Android QR handoff
        ├── ContentView.swift              # TransferView hosting all 4 cross-platform transfer modes
        ├── BridgeModeCardsView.swift      # Direct Android & PC Bridge action cards + manual link input
        ├── ActiveSessionView.swift        # Active QR share/receive card & Wi-Fi/Hotspot switcher
        └── ScannerAndPickers.swift        # CoreImage QR generator, PHPicker (Live Photo & Video), Files & QR scanner
```

## Build `.ipa` from CLI (macOS + Xcode)

```bash
bash packaging/build-ios-ipa.sh
```

Compiles all Swift sources under `ios-companion/Sources/` with `xcrun --sdk iphoneos swiftc -target arm64-apple-ios16.0`, generates both iPhone (`60@2x/3x`) and iPad (`76@2x`, `83.5@2x`) app icons, validates `Info.plist` with `plutil -lint`, and packages `dist/LivePhoto-Receiver-ios.ipa` for Sideloadly / AltStore / SideStore / Xcode.
