# iPhone LivePhoto Receiver (Direct Android ↔ iPhone & PC Bridge)

A modular, zero-dependency SwiftUI iOS 16+ companion app that turns your iPhone into a **computer-optional Live Photo bridge** with 4 transfer modes:

## 1. Direct iPhone ↔ Android Live Photo Bridge (No PC, No Android App)

Works completely offline over the **same Wi-Fi** or your **iPhone Personal Hotspot** (`bridge100`):

### iPhone Live Photo → Android Motion Photo
1. Open **LivePhoto Receiver** → **Direct Android (直连安卓)** → tap **Send Live Photo to Android (发实况照片给安卓)**.
2. Pick any Live Photo from your iPhone Photos library.
3. The iPhone extracts the unmodified full-resolution `.HEIC`/`.JPG` + `.MOV`, converts the cover to high-quality JPEG (preserving full resolution & EXIF orientation), losslessly remuxes the video to clean ISO `.MP4`, assembles a standard Google/Android Motion Photo (`MVIMG_*.jpg` with XMP v2 `Container:Directory` + legacy `MicroVideo` metadata), and starts an on-device HTTP server with a QR code.
4. Scan the QR code on any Android phone (browser / camera / WeChat) and tap **Save Android Motion Photo (.jpg)** — no Android app required.

### Android Motion Photo → iPhone Live Photo
1. Open **LivePhoto Receiver** → **Direct Android (直连安卓)** → tap **Receive from Android (接收安卓动态照片)**.
2. The iPhone starts an on-device HTTP upload server and displays a QR code.
3. Scan the QR code on Android and pick an original Android Motion Photo `.jpg` (Pixel, Samsung `MotionPhoto_Data`, Xiaomi, OPPO, vivo, etc.) or short video in Android Chrome.
4. The iPhone splits `[JPEG]` + `[MP4]`, writes a paired full-resolution `.heic` still (`MakerApple["17"]`) and losslessly remuxes the MP4 to a QuickTime `.mov` with `content.identifier`, `still-image-time`, `live-photo-still-image-transform`, and per-frame `live-photo-info` metadata, then saves it natively via `PHAssetCreationRequest` straight into iPhone Photos!

## 2. PC ↔ iPhone Two-Way Bridge (LivePhoto Studio)

Apple does not allow Windows USB transfers or iPhone Safari to pair a custom `.jpg`/`.heic` + `.mov` into a real Live Photo in Photos. The only official API that saves paired files **losslessly with all 3 Lock Screen metadata entries intact** is iOS PhotoKit (`PHAssetCreationRequest`).

- **PC → iPhone**: In LivePhoto Studio on Windows/macOS, click **Send to Phone (Wi-Fi QR)**, then scan with **Receive from PC (扫码接收电脑实况)** (or open via `livephotostudio://import?manifest=...`).
- **iPhone → PC**: In LivePhoto Studio, open the **Phone Upload QR**, then tap **Send Live Photo to PC (发实况原画到电脑)** to upload unmodified `.HEIC` + `.MOV` pairs wirelessly.

## Architecture & Source Layout

Structured in Clean/MVVM layers with protocol-oriented service boundaries and zero third-party packages:

```text
ios-companion/
├── Info.plist
├── README.md
└── Sources/
    ├── App/
    │   └── LivePhotoReceiverApp.swift     # @main entry point & deep-link (.onOpenURL) wiring
    ├── Models/
    │   └── BridgeModels.swift             # Domain models, manifest, transfer session & errors
    ├── Codec/
    │   └── MotionPhotoCodec.swift         # Pure-Swift XMP v2+v1 & Samsung MotionPhoto_Data codec
    ├── Media/
    │   ├── ImageEncoder.swift             # ImageIO cover JPEG, preview thumbnails & MakerApple["17"]
    │   ├── LockScreenMetadata.swift       # QuickTime content ID, still-image-time & per-frame live-photo-info
    │   ├── LivePhotoAssembler.swift       # AVAssetReader/Writer 3-metadata remuxer & PhotoKit save
    │   └── LivePhotoExporter.swift        # PHAssetResourceManager export & AVMutableComposition MP4 passthrough
    ├── Network/
    │   ├── NetworkInterfaces.swift        # Darwin getifaddrs Wi-Fi (en0) / Hotspot (bridge100) discovery
    │   ├── BridgeHTMLTemplates.swift      # Self-contained mobile HTML/CSS/JS download & upload pages
    │   ├── HTTPConnectionHandler.swift    # Streaming HTTP/1.1 download & upload connection handler
    │   ├── LocalHTTPServer.swift          # Network.framework NWListener server & connection lifecycle
    │   └── PCBridgeClient.swift           # PC <-> iPhone manifest download & unmodified pair upload
    ├── ViewModels/
    │   └── BridgeViewModel.swift          # @MainActor ObservableObject 4-mode state machine
    └── Views/
        ├── ContentView.swift              # Root NavigationStack, mode switcher, status/busy banners
        ├── BridgeModeCardsView.swift      # Direct Android & PC Bridge action cards + manual link input
        ├── ActiveSessionView.swift        # Active QR share/receive card & Wi-Fi/Hotspot switcher
        └── ScannerAndPickers.swift        # CoreImage QR generator, PHPicker & AVCapture QR scanner
```

## Build `.ipa` from CLI (macOS + Xcode)

```bash
bash packaging/build-ios-ipa.sh
```

Compiles all Swift sources under `ios-companion/Sources/` directly with `xcrun --sdk iphoneos swiftc` (only built-in Apple iOS 16+ frameworks: `SwiftUI`, `UIKit`, `AVFoundation`, `CoreGraphics`, `CoreImage`, `CoreMedia`, `CoreVideo`, `ImageIO`, `UniformTypeIdentifiers`, `Network`, `Photos`, `PhotosUI`, `Darwin`) and packages `dist/LivePhoto-Receiver-ios.ipa` for Sideloadly / AltStore / SideStore / Xcode.

## Quick setup in Xcode (Alternative)

1. Open Xcode → **File → New → Project → iOS → App** (Interface: SwiftUI, Product Name: `LivePhotoReceiver`, Minimum Deployments: iOS 16.0).
2. Remove the generated `*App.swift` and `ContentView.swift`, then drag the entire `ios-companion/Sources/` folder into the project target (Create groups).
3. Copy the permission keys and URL scheme from `ios-companion/Info.plist`:
   - `NSCameraUsageDescription`
   - `NSPhotoLibraryUsageDescription`
   - `NSPhotoLibraryAddUsageDescription`
   - `NSLocalNetworkUsageDescription`
   - `NSAppTransportSecurity` → `NSAllowsLocalNetworking` = `YES`
   - **URL Types** → URL Schemes: `livephotostudio`
4. Connect your iPhone and run with your Apple ID.
