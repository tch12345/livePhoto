# LivePhoto Bridge (Android Companion)

Native Android companion app for **LivePhoto Studio**, written in Kotlin + Jetpack Compose (Material 3) with **zero Google Play Services dependencies** so it installs and runs cleanly on every global and China-market Android phone (Android 8.0 / API 26+).

## Features

- **Scan to Receive Motion Photo (扫码接收动态照片)**
  - Scans LAN QR codes from **PC/Mac LivePhoto Studio**, **iPhone LivePhoto Receiver**, or another **Android LivePhoto Bridge**.
  - Downloads `GET /{token}/android.jpg` (`MVIMG_*.jpg`) and saves directly into your system Gallery (`DCIM/LivePhotoStudio/`) via Android Scoped Storage (`MediaStore`), ready to play as a Motion Photo in Google Photos, Xiaomi, Samsung, OPPO, vivo, and Honor galleries.
- **Send Motion Photo via QR (选动态照片扫码发送)**
  - Picks raw unmodified `.jpg` Motion Photos (preserving embedded MP4 payloads) or videos, verifies embedded MP4 via `MotionPhotoCodec`, and uploads via `POST /{token}/upload` (`X-Filename`) + `POST /{token}/done` to iPhone or PC.
  - Supports **Android Share Sheet** (`Intent.ACTION_SEND` for `image/jpeg` and `video/*`) so you can share directly from your Gallery into LivePhoto Bridge.
- **Direct On-Device Host Mode (分享动态照片 / 本机扫码接收)**
  - **Share via QR**: Verifies your Motion Photo, starts an on-device HTTP server (`GET /{token}/`, `/android.jpg`, `/manifest.json`), and displays a scannable QR code with Wi-Fi / Hotspot IP switcher.
  - **Receive via QR**: Hosts a local upload endpoint (`POST /{token}/upload`) + browser upload page so iPhone, PC, or another device can send `MVIMG_*.jpg` directly into `DCIM/LivePhotoStudio/`.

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
        │   │   ├── MainActivity.kt              # Launcher + Share Sheet ACTION_SEND entry
        │   │   ├── codec/
        │   │   │   └── MotionPhotoCodec.kt      # Pure Kotlin XMP v2 + v1 + Samsung codec
        │   │   ├── domain/
        │   │   │   ├── BridgeModels.kt          # Pure Kotlin domain models
        │   │   │   ├── MediaRepository.kt       # Repository abstraction
        │   │   │   └── TransferProtocol.kt      # Pure Kotlin LAN URL / filename / manifest protocol
        │   │   ├── data/
        │   │   │   └── MediaStoreRepository.kt  # Scoped Storage (API 29+) + legacy DCIM (API 26-28)
        │   │   ├── network/
        │   │   │   ├── NetworkUtils.kt          # Wi-Fi & Hotspot IPv4 discovery
        │   │   │   ├── LocalHttpServer.kt       # ServerSocket HTTP/1.1 send/receive server
        │   │   │   ├── TransferHtmlPages.kt     # Bilingual browser fallback HTML pages
        │   │   │   └── TransferClient.kt        # Streaming HttpURLConnection client
        │   │   ├── qr/
        │   │   │   ├── QrCodeBitmap.kt          # ZXing QRCodeWriter bitmap encoder
        │   │   │   └── QrScannerScreen.kt       # CameraX Preview + ImageAnalysis + ZXing decoder
        │   │   └── ui/
        │   │       ├── BridgeContract.kt        # UDF BridgeUiState & BridgeUiEvent
        │   │       ├── BridgeViewModel.kt       # ViewModel + StateFlow coordinator
        │   │       ├── BridgeScreen.kt          # Material 3 scaffold & navigation
        │   │       ├── components/
        │   │       │   ├── ScanTabContent.kt    # Receive / Send / Manual URL UI
        │   │       │   └── HostTabContent.kt    # On-device QR Share / Receive UI
        │   │       └── theme/Theme.kt           # Material 3 Light/Dark + Dynamic Color
        │   └── res/
        │       ├── values/strings.xml           # English strings
        │       ├── values-zh-rCN/strings.xml    # Simplified Chinese strings
        │       ├── values/themes.xml
        │       ├── drawable/ic_launcher_*.xml   # Adaptive vector icon
        │       └── mipmap-anydpi-v26/ic_launcher*.xml
        └── test/kotlin/com/livephotostudio/bridge/
            ├── codec/MotionPhotoCodecTest.kt
            ├── domain/TransferProtocolTest.kt
            └── network/LocalHttpServerTest.kt
```

## Building Locally

Requires **JDK 17+**, **Android SDK (API 35)** (`ANDROID_HOME`), and **Gradle 8.9+** (or Android Studio Ladybug+):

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
2. Open the APK on your Android phone and allow installing from your browser/file manager.
3. Connect both devices to the same Wi-Fi network (or Personal Hotspot) and scan!
