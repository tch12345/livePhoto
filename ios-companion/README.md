# iPhone LivePhoto Receiver (Companion App)

Apple does not allow Windows USB transfers or iPhone Safari to pair a custom `.jpg`/`.heic` + `.mov` into a real Live Photo in Photos.
The only official API that saves our paired files **losslessly with all 3 Lock Screen metadata entries intact** is iOS PhotoKit (`PHAssetCreationRequest`).

`LivePhotoReceiverApp.swift` is a single-file SwiftUI iOS 16+ receiver app that pairs with LivePhoto Studio's **Send to Phone (Wi-Fi QR)** button.

## Quick setup in Xcode (5 minutes)

1. Open Xcode → **File → New → Project → iOS → App** (Interface: SwiftUI, Product Name: `LivePhotoReceiver`).
2. Replace the generated `*App.swift` file with `LivePhotoReceiverApp.swift`.
3. In **Target → Info**, add:
   - `NSCameraUsageDescription`: `Scan the Wi-Fi transfer QR code from LivePhoto Studio.`
   - `NSPhotoLibraryAddUsageDescription`: `Save Live Photos received from LivePhoto Studio to your Photos library.`
   - `NSAppTransportSecurity` → `NSAllowsLocalNetworking` = `YES` (allows local Wi-Fi HTTP transfer from your PC).
   - **URL Types** → URL Schemes: `livephotostudio` (lets Safari's "Open in iPhone LivePhoto Receiver" button launch the app directly).
4. Connect your iPhone and run with your free Apple ID (or deploy via TestFlight / AltStore).

## Usage

1. In LivePhoto Studio on Windows (or macOS), click **Send to Phone (Wi-Fi QR)** after creating a Live Photo.
2. Make sure your iPhone and PC are on the same Wi-Fi network.
3. Open **LivePhoto Receiver** on your iPhone and tap **Scan QR Code** (or scan with the iPhone Camera app and tap the blue button on the transfer page).
4. The Live Photo is saved straight to your iPhone Photos app, ready to set as a Lock Screen Live Wallpaper.
