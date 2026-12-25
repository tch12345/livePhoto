import AVFoundation
import Photos
import SwiftUI

/// Minimal iOS 16+ companion receiver for LivePhoto Studio (Windows & macOS).
///
/// Scans the Wi-Fi QR code shown by LivePhoto Studio (or opens via
/// `livephotostudio://import?manifest=<url>`), downloads the paired cover photo
/// and `.mov`, and saves them directly into iPhone Photos via Apple's official
/// `PHAssetCreationRequest` — 100% lossless with all Lock Screen metadata intact.
@main
struct LivePhotoReceiverApp: App {
    @StateObject private var model = ReceiverModel()

    var body: some Scene {
        WindowGroup {
            ReceiverView(model: model)
                .onOpenURL { url in
                    model.handleIncomingURL(url)
                }
        }
    }
}

private struct TransferManifest: Decodable {
    let version: Int
    let title: String
    let photo_filename: String
    let video_filename: String
    let photo_url: String
    let video_url: String
}

@MainActor
final class ReceiverModel: ObservableObject {
    @Published var status: String = "Scan the QR code in LivePhoto Studio to import directly into Photos."
    @Published var isBusy = false
    @Published var isScanning = false
    @Published var manualURL = ""

    func handleIncomingURL(_ url: URL) {
        if url.scheme == "livephotostudio",
           let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
           let manifest = components.queryItems?.first(where: { $0.name == "manifest" })?.value {
            Task { await importFromManifestURL(manifest) }
            return
        }
        Task { await importFromScannedString(url.absoluteString) }
    }

    func importFromScannedString(_ raw: String) async {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let manifestURL = trimmed.hasSuffix("/manifest.json")
            ? trimmed
            : trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/")) + "/manifest.json"
        await importFromManifestURL(manifestURL)
    }

    func importFromManifestURL(_ urlString: String) async {
        guard !isBusy, let url = URL(string: urlString) else {
            status = "Invalid transfer URL."
            return
        }
        isBusy = true
        status = "Downloading Live Photo from computer..."
        defer { isBusy = false }

        do {
            let (data, _) = try await URLSession.shared.data(from: url)
            let manifest = try JSONDecoder().decode(TransferManifest.self, from: data)
            guard let photoRemote = URL(string: manifest.photo_url),
                  let videoRemote = URL(string: manifest.video_url) else {
                status = "Manifest contains invalid media URLs."
                return
            }

            let tempDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-import-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: tempDir) }

            let (photoTmp, _) = try await URLSession.shared.download(from: photoRemote)
            let photoLocal = tempDir.appendingPathComponent(manifest.photo_filename)
            try FileManager.default.moveItem(at: photoTmp, to: photoLocal)

            let (videoTmp, _) = try await URLSession.shared.download(from: videoRemote)
            let videoLocal = tempDir.appendingPathComponent(manifest.video_filename)
            try FileManager.default.moveItem(at: videoTmp, to: videoLocal)

            let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
            guard auth == .authorized || auth == .limited else {
                status = "Photos permission denied. Allow Add Photos Only in iPhone Settings."
                return
            }

            status = "Saving Live Photo to Photos..."
            try await PHPhotoLibrary.shared().performChanges {
                let request = PHAssetCreationRequest.forAsset()
                request.addResource(with: .photo, fileURL: photoLocal, options: nil)
                request.addResource(with: .pairedVideo, fileURL: videoLocal, options: nil)
            }
            status = "Saved \"\(manifest.title)\" as a real Live Photo! You can now set it as your Lock Screen wallpaper in Photos."
        } catch {
            status = "Import failed: \(error.localizedDescription)"
        }
    }
}

struct ReceiverView: View {
    @ObservedObject var model: ReceiverModel

    var body: some View {
        NavigationStack {
            VStack(spacing: 20) {
                Image(systemName: "livephoto")
                    .font(.system(size: 56))
                    .foregroundStyle(.blue)

                Text("LivePhoto Studio Receiver")
                    .font(.title2.bold())

                Text(model.status)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal)

                if model.isBusy {
                    ProgressView()
                } else {
                    Button {
                        model.isScanning = true
                    } label: {
                        Label("Scan QR Code", systemImage: "qrcode.viewfinder")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)

                    HStack {
                        TextField("http://192.168.x.x:port/...", text: $model.manualURL)
                            .textFieldStyle(.roundedBorder)
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
                        Button("Import") {
                            Task { await model.importFromScannedString(model.manualURL) }
                        }
                        .buttonStyle(.bordered)
                    }
                }
            }
            .padding(24)
            .sheet(isPresented: $model.isScanning) {
                QRScannerView { scanned in
                    model.isScanning = false
                    Task { await model.importFromScannedString(scanned) }
                }
            }
        }
    }
}

struct QRScannerView: UIViewControllerRepresentable {
    let onScanned: (String) -> Void

    func makeUIViewController(context: Context) -> ScannerController {
        let controller = ScannerController()
        controller.onScanned = onScanned
        return controller
    }

    func updateUIViewController(_ uiViewController: ScannerController, context: Context) {}
}

final class ScannerController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onScanned: ((String) -> Void)?
    private let session = AVCaptureSession()
    private var didFinish = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input) else { return }
        session.addInput(input)

        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else { return }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]

        let preview = AVCaptureVideoPreviewLayer(session: session)
        preview.frame = view.bounds
        preview.videoGravity = .resizeAspectFill
        view.layer.addSublayer(preview)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            self?.session.startRunning()
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        if session.isRunning { session.stopRunning() }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard !didFinish,
              let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let value = obj.stringValue else { return }
        didFinish = true
        session.stopRunning()
        onScanned?(value)
    }
}
