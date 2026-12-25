import AVFoundation
import Photos
import SwiftUI
import UIKit

/// Companion iOS/iPadOS 16+ receiver for LivePhoto Studio (Windows & macOS).
///
/// Scans the Wi-Fi QR code shown by LivePhoto Studio (or opens via
/// `livephotostudio://import?manifest=<url>`), downloads the full-resolution
/// cover photo (up to 4K) and Lock-Screen-safe `.mov`, and saves them directly
/// into iPhone / iPad Photos via Apple's official `PHAssetCreationRequest` —
/// 100% lossless with all Lock Screen metadata intact.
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
    @Published var status: String = "点击下方按钮扫描电脑端二维码，直接原画存入相册实况照片。\nTap Scan QR Code to import a true Live Photo directly into Photos."
    @Published var isBusy = false
    @Published var isSuccess = false
    @Published var isScanning = false
    @Published var manualURL = ""
    @Published var previewImage: UIImage?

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
        if let url = URL(string: trimmed), url.scheme == "livephotostudio" {
            handleIncomingURL(url)
            return
        }
        let manifestURL = trimmed.hasSuffix("/manifest.json")
            ? trimmed
            : trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/")) + "/manifest.json"
        await importFromManifestURL(manifestURL)
    }

    func importFromManifestURL(_ urlString: String) async {
        guard !isBusy, let url = URL(string: urlString) else {
            status = "传输链接无效 / Invalid transfer URL."
            isSuccess = false
            return
        }
        isBusy = true
        isSuccess = false
        status = "正在从电脑下载 4K 封面与实况视频…\nDownloading Live Photo from computer..."
        defer { isBusy = false }

        do {
            let (data, response) = try await URLSession.shared.data(from: url)
            if let http = response as? HTTPURLResponse, http.statusCode != 200 {
                status = "连接失败（HTTP \(http.statusCode)），请确认电脑端传输弹窗未关闭。\nConnection failed (HTTP \(http.statusCode))."
                return
            }
            let manifest = try JSONDecoder().decode(TransferManifest.self, from: data)
            guard let photoRemote = URL(string: manifest.photo_url),
                  let videoRemote = URL(string: manifest.video_url) else {
                status = "传输清单中的文件地址无效 / Invalid media URLs in manifest."
                return
            }

            let tempDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-import-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: tempDir) }

            let (photoTmp, _) = try await URLSession.shared.download(from: photoRemote)
            let photoLocal = tempDir.appendingPathComponent(manifest.photo_filename)
            try FileManager.default.moveItem(at: photoTmp, to: photoLocal)
            if let imgData = try? Data(contentsOf: photoLocal), let uiImg = UIImage(data: imgData) {
                previewImage = uiImg
            }

            let (videoTmp, _) = try await URLSession.shared.download(from: videoRemote)
            let videoLocal = tempDir.appendingPathComponent(manifest.video_filename)
            try FileManager.default.moveItem(at: videoTmp, to: videoLocal)

            let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
            guard auth == .authorized || auth == .limited else {
                status = "没有相册写入权限，请在「设置 > 隐私 > 照片」中允许添加照片。\nPhotos permission denied."
                return
            }

            status = "正在写入 iPhone 系统相册（原生实况照片）…\nSaving native Live Photo to Photos..."
            try await PHPhotoLibrary.shared().performChanges {
                let request = PHAssetCreationRequest.forAsset()
                request.addResource(with: .photo, fileURL: photoLocal, options: nil)
                request.addResource(with: .pairedVideo, fileURL: videoLocal, options: nil)
            }
            isSuccess = true
            status = "已成功存入相册：「\(manifest.title)」\n现在可以直接在相册或锁屏设为动态壁纸！\nSaved as a real Live Photo in Photos."
        } catch {
            status = "导入失败：\(error.localizedDescription)\n请确认手机与电脑在同一 Wi-Fi，且电脑防火墙已允许专用网络。"
        }
    }

    func openPhotosApp() {
        if let url = URL(string: "photos-redirect://") {
            UIApplication.shared.open(url)
        }
    }
}

struct ReceiverView: View {
    @ObservedObject var model: ReceiverModel

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 20) {
                    if let preview = model.previewImage {
                        Image(uiImage: preview)
                            .resizable()
                            .scaledToFit()
                            .frame(maxHeight: 260)
                            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                            .shadow(radius: 8, y: 4)
                    } else {
                        Image(systemName: "livephoto")
                            .font(.system(size: 56))
                            .foregroundStyle(.blue)
                            .padding(.top, 12)
                    }

                    Text("LivePhoto Studio Receiver")
                        .font(.title2.bold())

                    Text(model.status)
                        .font(.subheadline)
                        .foregroundStyle(model.isSuccess ? .green : .secondary)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal)

                    if model.isBusy {
                        ProgressView()
                            .controlSize(.large)
                            .padding(.vertical, 8)
                    } else {
                        Button {
                            model.isScanning = true
                        } label: {
                            Label("扫描电脑二维码 / Scan QR Code", systemImage: "qrcode.viewfinder")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.large)

                        if model.isSuccess {
                            Button {
                                model.openPhotosApp()
                            } label: {
                                Label("打开相册设为壁纸 / Open Photos", systemImage: "photo.on.rectangle")
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.large)
                        }

                        VStack(alignment: .leading, spacing: 8) {
                            Text("或粘贴电脑端传输链接 / Or paste link")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            HStack {
                                TextField("http://192.168.x.x:port/...", text: $model.manualURL)
                                    .textFieldStyle(.roundedBorder)
                                    .autocorrectionDisabled()
                                    .textInputAutocapitalization(.never)
                                Button("导入") {
                                    Task { await model.importFromScannedString(model.manualURL) }
                                }
                                .buttonStyle(.bordered)
                            }
                        }
                        .padding(.top, 8)
                    }
                }
                .padding(24)
            }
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
