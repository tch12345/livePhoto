# LivePhoto Studio for Android (Phone & Tablet, v0.6.0)

Standalone, computer-optional native Android app for **LivePhoto Studio** (Android 8.0–15 / API 26–35), written in Kotlin + Jetpack Compose (Material 3) with **zero Google Play Services** and **zero FFmpeg**. Its only native library is the small Rust core that every LivePhoto Studio app shares (`crates/livephoto-ffi`).

Create **Motion Photos for Samsung One UI and Google Photos** directly from any video on your phone or tablet, and transfer bidirectionally with **iPhone**, **iPad**, **Mac**, **Windows**, or another Android over Wi-Fi / Hotspot QR codes.

## Features

### 1. Standalone Studio (工作台 — On-Device Video → Motion Photo)
- **Zero PC, Zero Re-encoding**: Uses Android's built-in `MediaMetadataRetriever`, `MediaExtractor`, and `MediaMuxer` (API 26+) to losslessly remux your chosen clip (`[start, end]`) starting on a clean keyframe while preserving original video/audio tracks and orientation metadata.
- **Interactive Trim & Cover Selection**: Scrub Clip Start, Clip Duration (`0.5–6.0s`, with Lock Fit up to `15s`, with `1.5–3.0s` golden range guidance), and Cover Frame with live preview extraction and one-tap **Optimal 2.5s** (75% cover keyframe).
- **Dual Samsung SEFT + Google XMP Packaging**: Packages the full-resolution 95% JPEG cover and trimmed MP4 with the shared Rust core, in small pieces from file to file, with BOTH Samsung Gallery SEFT (`MotionPhoto_Data` + `MotionPhoto_Version="mpv3"` + `SEFH`/`SEFT`) AND Google XMP v2 `Container:Directory` + legacy MicroVideo v1, then re-verifies the bytes before saving to `DCIM/LivePhotoStudio/MVIMG_*.jpg`.
- **Remove Sound**: Leaves the audio track out, for a copied and for an encoded clip.
- **Keep Place and Camera**: Copies the GPS place and the camera make and model of the video into the photo's EXIF when the video names them. The date is always today, so galleries show the new photo first. The app does not ask for `ACCESS_MEDIA_LOCATION`, so Android may hide the place of gallery videos.
- **Filmstrip**: Small frames of the whole video in the bar below the trimmer.
- **Find Best Moment**: Looks through the first minute for smooth motion and a sharp cover, with the rule every app shares (`spec/best-moment.json`).
- **Playback Direction**: Forward, Reverse or Bounce, with the rule every app shares (`playback` in `spec/adjustments.json`). Reverse and Bounce are encoded once, have no sound, and do not apply to a collage.
- **Batch**: Converts several videos one after the other with their recommended clips, then adds all finished photos to the Gallery.
- **Marks for Xiaomi, OPPO and vivo**: Every photo also gets the marks those galleries are said to look for (`spec/android-brands.json`). They have not been tried on such phones.
- **Rotate 90° and Flip Left to Right**: Turns the video, in a collage the selected one, before everything else (`turn` in `spec/adjustments.json`). Without framing the clip keeps its own, turned shape. It is encoded once and keeps its sound.
- **Undo and Redo**: For the clip, the main frame, framing, turns, collage, motion, direction and "Keep original video". A whole drag is one step.
- **Tools in Recent**: Save a GIF, all frames, or the photo and the video as two files, or make a copy with another cover. Everything is saved as new files.
- **Android Share Sheet Integration**: Sharing a video from Gallery opens directly in **Studio** (and also preloads it for Transfer); sharing a JPEG Motion Photo opens directly in **Transfer**.

### 2. Bidirectional Transfer (互传 — Scan & Host QR)
- **Scan to Receive**: Scans LAN QR codes from PC/Mac LivePhoto Studio, iPhone LivePhoto Receiver, or another Android, saves `MVIMG_*.jpg` to `DCIM/LivePhotoStudio/`, and records it in **Recent**.
- **Scan to Send**: Picks raw unmodified `.jpg` Motion Photos (preserving appended MP4 payloads) or videos and uploads losslessly via `POST /{token}/upload` + `POST /{token}/done`.
- **On-Device Host QR**: Starts a local HTTP server (`LocalHttpServer`) with Wi-Fi / Hotspot IP selector to share or receive Motion Photos directly from iPhone, PC, or any browser.

### 3. Recent History (最近 — Instant Re-Share)
- Atomic JSON history (`filesDir/recent_history.json`) with managed local copies so both Studio-created and LAN-received Motion Photos display thumbnails, duration/resolution/size metadata, and `Samsung SEFT + XMP` badges with one-tap **Open in Gallery**, **Host Share QR**, and **Scan-Send to iPhone**.

### 4. Adaptive Phone & Tablet Layout (Material 3)
- **Compact (`< 600dp` — Phone)**: Bottom `NavigationBar` (`Studio` / `Transfer` / `Recent`) with a segmented `Scan Transfer` / `Host QR` switch.
- **Medium / Expanded (`>= 600dp` — Tablet, Foldable, Landscape)**: Left `NavigationRail` + two-pane Studio (preview & timeline left, metadata & actions right) + side-by-side Transfer & two-column Recent cards.

## Architecture (Clean Architecture + UDF)

```text
android-companion/
├── settings.gradle.kts
├── build.gradle.kts
├── gradle.properties
└── app/
    ├── build.gradle.kts
    └── src/
        ├── main/
        │   ├── AndroidManifest.xml
        │   ├── kotlin/com/livephotostudio/bridge/
        │   │   ├── MainActivity.kt                  # Launcher + Share Sheet ACTION_SEND router
        │   │   ├── codec/
        │   │   │   └── PhotoExif.kt                 # Place and camera in the EXIF data, plus GIF and camera names
        │   │   ├── domain/
        │   │   │   ├── BridgeModels.kt              # Pure Kotlin navigation & transfer models
        │   │   │   ├── StudioModels.kt              # Trim arithmetic, history models & questions to the Rust core
        │   │   │   ├── MediaRepository.kt           # Repository abstraction
        │   │   │   └── TransferProtocol.kt          # Pure Kotlin LAN URL / filename / manifest protocol
        │   │   ├── media/
        │   │   │   └── VideoMotionPhotoCreator.kt   # MediaExtractor + MediaMuxer lossless Motion Photo creator
        │   │   ├── data/
        │   │   │   ├── MediaStoreRepository.kt      # Scoped Storage (API 29+) + legacy DCIM (API 26-28)
        │   │   │   └── RecentHistoryStore.kt        # Atomic JSON history + local re-share cache
        │   │   ├── network/
        │   │   │   ├── NetworkUtils.kt              # Wi-Fi & Hotspot IPv4 discovery
        │   │   │   ├── LocalHttpServer.kt           # ServerSocket HTTP/1.1 send/receive server
        │   │   │   ├── TransferHtmlPages.kt         # Bilingual browser fallback HTML pages
        │   │   │   └── TransferClient.kt            # Streaming HttpURLConnection client
        │   │   ├── qr/
        │   │   │   ├── QrCodeBitmap.kt              # ZXing QRCodeWriter bitmap encoder
        │   │   │   └── QrScannerScreen.kt           # CameraX Preview + ImageAnalysis + ZXing decoder
        │   │   └── ui/
        │   │       ├── BridgeContract.kt            # UDF BridgeUiState & BridgeUiEvent
        │   │       ├── BridgeViewModel.kt           # ViewModel + StateFlow coordinator
        │   │       ├── BridgeScreen.kt              # Adaptive BoxWithConstraints NavigationBar / NavigationRail
        │   │       ├── studio/
        │   │       │   └── StudioTabContent.kt      # Standalone Video -> Motion Photo UI (1-pane / 2-pane)
        │   │       ├── recent/
        │   │       │   └── RecentTabContent.kt      # Recent history grid with thumbnails & one-tap share
        │   │       ├── components/
        │   │       │   ├── ScanTabContent.kt        # Receive / Send / Manual URL UI
        │   │       │   └── HostTabContent.kt        # On-device QR Share / Receive UI
        │   │       └── theme/Theme.kt               # Material 3 Light/Dark + Dynamic Color
        │   └── res/
        │       ├── values/strings.xml               # English strings
        │       ├── values-zh-rCN/strings.xml        # Simplified Chinese strings
        │       ├── values/themes.xml
        │       ├── drawable/ic_launcher_*.xml       # Adaptive vector icon
        │       └── mipmap-anydpi-v26/ic_launcher*.xml
        └── test/kotlin/com/livephotostudio/bridge/
            ├── codec/PhotoFilesTest.kt
            ├── domain/StudioTrimPlanTest.kt
            ├── domain/TransferProtocolTest.kt
            └── network/LocalHttpServerTest.kt
```

## Building Locally

Requires **JDK 17+**, **Android SDK (API 35)** with an **NDK** (`ANDROID_HOME`), **Rust** from rustup (the shared rules in `crates/livephoto-ffi`, built by Gradle), and **Gradle 8.9+** (or Android Studio Ladybug+):

```bash
# Run unit tests + build signed release APK to dist/LivePhoto-Bridge-android.apk
bash packaging/build-android-apk.sh
```

Or run Gradle directly inside `android-companion/`:

```bash
cd android-companion
gradle testDebugUnitTest
gradle assembleRelease
```

## Installing from GitHub Releases

1. Download `LivePhoto-Bridge-android.apk` from the latest GitHub Release.
2. Open the APK on your Android phone or tablet and allow installing from your browser/file manager (`applicationId = "com.livephotostudio.bridge"` upgrades smoothly over v0.5.x).
3. Create Motion Photos directly in **Studio**, or connect to the same Wi-Fi / Hotspot to transfer with iPhone or PC!
