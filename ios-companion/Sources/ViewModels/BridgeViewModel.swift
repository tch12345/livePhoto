import Foundation
import Photos
import SwiftUI
import UIKit

/// Main-actor MVVM state machine coordinating all four Live Photo transfer modes.
///
/// Media conversion, PhotoKit I/O, network discovery, local HTTP serving, and PC transfers are
/// delegated to protocol-typed dependencies so every layer remains decoupled and testable.
@MainActor
final class BridgeViewModel: ObservableObject {
    // MARK: - Published UI State

    @Published var activeTab: BridgeTab = .directAndroid
    @Published var status: String = "免电脑直连安卓互传实况照片，或与电脑端 LivePhoto Studio 双向互传。\nDirect iPhone ↔ Android Live Photo bridge (no PC) or PC two-way sync."
    @Published var isBusy = false
    @Published var isSuccess = false
    @Published var isError = false
    @Published var isScanning = false
    @Published var isPickingPhoto = false
    @Published var scanPurpose: ScanPurpose = .receiveFromPC
    @Published var pickerPurpose: PickerPurpose = .sendToAndroidDirect
    @Published var manualURL = ""
    @Published var uploadTargetBaseURL = ""
    @Published var previewImage: UIImage?
    @Published var activeSession: ActiveDirectSession?
    @Published var copiedLinkToast = false

    // MARK: - Cross-Tab Callbacks

    var onDeepLinkRequested: (() -> Void)?
    var onImportedLivePhoto: ((String, RecentItemKind, Data?, Double) -> Void)?

    // MARK: - Dependencies & Session Handles

    private let exporter: any LivePhotoExporting
    private let assembler: any LivePhotoAssembling
    private let pcClient: any PCBridgeClientProtocol
    private let networkDiscovery: any NetworkEndpointDiscovering
    private let serverFactory: LocalHTTPServerFactory

    private var httpServer: (any LocalHTTPServing)?
    private var sessionTempDir: URL?

    init(
        exporter: any LivePhotoExporting = LivePhotoExporter(),
        assembler: any LivePhotoAssembling = LivePhotoAssembler(),
        pcClient: any PCBridgeClientProtocol = PCBridgeClient(),
        networkDiscovery: any NetworkEndpointDiscovering = NetworkInterfaces(),
        serverFactory: @escaping LocalHTTPServerFactory = { LocalHTTPServer(config: $0) }
    ) {
        self.exporter = exporter
        self.assembler = assembler
        self.pcClient = pcClient
        self.networkDiscovery = networkDiscovery
        self.serverFactory = serverFactory
    }

    // MARK: - Mode 1: Direct iPhone Live Photo -> Android Motion Photo

    func startSendToAndroidFlow() async {
        stopDirectServer()
        let auth = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard auth == .authorized || auth == .limited else {
            setError("需要相册读取权限才能导出实况原画（.HEIC + .MOV），请在系统设置中允许访问照片。\nPhotos read permission required.")
            return
        }
        pickerPurpose = .sendToAndroidDirect
        isPickingPhoto = true
    }

    private func buildAndServeAndroidMotionPhoto(localIdentifier: String) async {
        guard !isBusy else { return }
        stopDirectServer()

        let endpoints = networkDiscovery.availableIPv4Endpoints()
        guard !endpoints.isEmpty else {
            setError(CompanionError.noLocalNetwork.localizedDescription)
            return
        }

        isBusy = true
        isSuccess = false
        isError = false
        status = "正在本机提取实况照片原件并封装安卓动态照片…\nExtracting Live Photo & building Android Motion Photo on-device..."
        defer { isBusy = false }

        do {
            let workDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-android-out-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: workDir, withIntermediateDirectories: true)
            var committedWorkDir = false
            defer {
                if !committedWorkDir {
                    try? FileManager.default.removeItem(at: workDir)
                }
            }

            status = "正在导出实况原图与视频（iCloud 照片会自动下载）…\nExporting unmodified photo & video..."
            let pair = try await exporter.exportUnmodifiedLivePhoto(
                localIdentifier: localIdentifier,
                to: workDir
            )

            status = "正在封装安卓通用动态照片（MVIMG_.jpg）…\nRemuxing MP4 & injecting Motion Photo XMP..."
            let built = try await exporter.convertLivePhotoToAndroidMotionPhoto(
                photoURL: pair.photoURL,
                movURL: pair.videoURL,
                outputDir: workDir
            )
            try? FileManager.default.removeItem(at: pair.photoURL)
            try? FileManager.default.removeItem(at: pair.videoURL)

            let token = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            let config = LocalServerConfig(
                mode: .serveToAndroid,
                token: token,
                androidFileURL: built.outputURL,
                androidFilename: built.filename,
                previewJPEGData: built.previewJPEGData,
                onAndroidDownload: { [weak self] in
                    Task { @MainActor [weak self] in
                        guard let self, var session = self.activeSession, session.kind == .serveToAndroid else { return }
                        session.transferCount += 1
                        session.lastEventText = "安卓已开始下载动态照片（第 \(session.transferCount) 次）！\nAndroid download started (#\(session.transferCount))."
                        self.activeSession = session
                        self.isSuccess = true
                        self.isError = false
                        self.status = session.lastEventText
                    }
                },
                onAndroidUpload: { _, _ in (false, "Unsupported") }
            )

            let server = serverFactory(config)
            let port = try await server.start()

            self.httpServer = server
            self.sessionTempDir = workDir
            committedWorkDir = true
            self.previewImage = UIImage(data: built.previewJPEGData)
            UIApplication.shared.isIdleTimerDisabled = true

            let sizeMB = String(format: "%.1f MB", Double(built.fileSizeBytes) / (1024.0 * 1024.0))
            let readyMsg = "安卓动态照片已就绪（\(sizeMB)）！请用安卓扫码或浏览器打开下方链接，一键保存。\nMotion Photo ready (\(sizeMB)). Scan QR with Android to save."
            self.activeSession = ActiveDirectSession(
                kind: .serveToAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: built.filename,
                transferCount: 0,
                lastEventText: "等待安卓扫码下载… / Waiting for Android download..."
            )
            self.isSuccess = true
            self.isError = false
            self.status = readyMsg
        } catch {
            setError(error.localizedDescription)
        }
    }

    /// Serves an already-created local Live Photo pair (from Studio or Recent) directly to Android
    /// as a standard Samsung SEFT + Google XMP Motion Photo (`MVIMG_*.jpg`) over local Wi-Fi QR.
    func serveLocalLivePhotoToAndroid(photoURL: URL, movURL: URL, title: String) async {
        guard !isBusy else { return }
        stopDirectServer()
        activeTab = .directAndroid

        let endpoints = networkDiscovery.availableIPv4Endpoints()
        guard !endpoints.isEmpty else {
            setError(CompanionError.noLocalNetwork.localizedDescription)
            return
        }

        guard FileManager.default.fileExists(atPath: photoURL.path),
              FileManager.default.fileExists(atPath: movURL.path) else {
            setError("找不到本地实况文件缓存，请从系统相册重新选择发送。\nCached Live Photo files not found; pick from Photos instead.")
            return
        }

        isBusy = true
        isSuccess = false
        isError = false
        status = "正在将「\(title)」封装为安卓动态照片（MVIMG_.jpg）…\nPackaging \(title) for Android..."
        defer { isBusy = false }

        do {
            let workDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-android-studio-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: workDir, withIntermediateDirectories: true)
            var committedWorkDir = false
            defer {
                if !committedWorkDir {
                    try? FileManager.default.removeItem(at: workDir)
                }
            }

            let built = try await exporter.convertLivePhotoToAndroidMotionPhoto(
                photoURL: photoURL,
                movURL: movURL,
                outputDir: workDir
            )

            let token = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            let config = LocalServerConfig(
                mode: .serveToAndroid,
                token: token,
                androidFileURL: built.outputURL,
                androidFilename: built.filename,
                previewJPEGData: built.previewJPEGData,
                onAndroidDownload: { [weak self] in
                    Task { @MainActor [weak self] in
                        guard let self, var session = self.activeSession, session.kind == .serveToAndroid else { return }
                        session.transferCount += 1
                        session.lastEventText = "安卓已开始下载动态照片（第 \(session.transferCount) 次）！\nAndroid download started (#\(session.transferCount))."
                        self.activeSession = session
                        self.isSuccess = true
                        self.isError = false
                        self.status = session.lastEventText
                    }
                },
                onAndroidUpload: { _, _ in (false, "Unsupported") }
            )

            let server = serverFactory(config)
            let port = try await server.start()

            self.httpServer = server
            self.sessionTempDir = workDir
            committedWorkDir = true
            self.previewImage = UIImage(data: built.previewJPEGData)
            UIApplication.shared.isIdleTimerDisabled = true

            let sizeMB = String(format: "%.1f MB", Double(built.fileSizeBytes) / (1024.0 * 1024.0))
            let readyMsg = "「\(title)」已封装为安卓动态照片（\(sizeMB)）！请用安卓扫码一键保存。\nReady for Android (\(sizeMB)). Scan QR to save."
            self.activeSession = ActiveDirectSession(
                kind: .serveToAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: built.filename,
                transferCount: 0,
                lastEventText: "等待安卓扫码下载… / Waiting for Android download..."
            )
            self.isSuccess = true
            self.isError = false
            self.status = readyMsg
        } catch {
            setError(error.localizedDescription)
        }
    }

    // MARK: - Mode 2: Direct Android Motion Photo -> iPhone Live Photo

    func startReceiveFromAndroidServer() async {
        guard !isBusy else { return }
        stopDirectServer()

        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            setError("没有相册写入权限，请在「设置 > 隐私 > 照片」中允许添加照片。\nPhotos add permission required.")
            return
        }

        let endpoints = networkDiscovery.availableIPv4Endpoints()
        guard !endpoints.isEmpty else {
            setError(CompanionError.noLocalNetwork.localizedDescription)
            return
        }

        isBusy = true
        isSuccess = false
        isError = false
        status = "正在启动本机接收服务…\nStarting on-device HTTP receive server..."
        defer { isBusy = false }

        do {
            let assembler = self.assembler
            let token = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            let config = LocalServerConfig(
                mode: .receiveFromAndroid,
                token: token,
                androidFileURL: nil,
                androidFilename: "",
                previewJPEGData: nil,
                onAndroidDownload: {},
                onAndroidUpload: { [weak self] fileURL, filename in
                    await MainActor.run { [weak self] in
                        self?.isError = false
                        self?.isSuccess = false
                        self?.status = "已收到「\(filename)」，正在转为原生 iPhone 实况照片…\nReceived \(filename), converting to native iPhone Live Photo..."
                        if var session = self?.activeSession {
                            session.lastEventText = "正在转换「\(filename)」… / Converting..."
                            self?.activeSession = session
                        }
                    }

                    do {
                        let imported = try await assembler.importAndroidUploadAsLivePhoto(
                            uploadedFileURL: fileURL,
                            originalFilename: filename
                        )
                        await MainActor.run { [weak self] in
                            guard let self else { return }
                            self.previewImage = imported.previewJPEGData.flatMap(UIImage.init(data:))
                            self.isSuccess = true
                            self.isError = false
                            let durStr = String(format: "%.1fs", imported.durationSec)
                            let msg = "已保存为原生 iPhone 实况照片（「\(imported.title)」，\(durStr)）！\nSaved as real iPhone Live Photo in Photos!"
                            self.status = msg
                            if var session = self.activeSession, session.kind == .receiveFromAndroid {
                                session.transferCount += 1
                                session.lastEventText = "已成功保存第 \(session.transferCount) 张实况照片！/ Saved #\(session.transferCount) Live Photo!"
                                self.activeSession = session
                            }
                            self.onImportedLivePhoto?(imported.title, .fromAndroid, imported.previewJPEGData, imported.durationSec)
                        }
                        return (true, "已保存为原生 iPhone 实况照片！/ Saved as real iPhone Live Photo!")
                    } catch {
                        let errText = error.localizedDescription
                        await MainActor.run { [weak self] in
                            self?.setError(errText)
                            if var session = self?.activeSession {
                                session.lastEventText = "接收失败，请确认上传的是原图动态照片。/ Conversion failed."
                                self?.activeSession = session
                            }
                        }
                        return (false, errText)
                    }
                }
            )

            let server = serverFactory(config)
            let port = try await server.start()

            self.httpServer = server
            UIApplication.shared.isIdleTimerDisabled = true
            self.activeSession = ActiveDirectSession(
                kind: .receiveFromAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: "",
                transferCount: 0,
                lastEventText: "等待安卓扫码上传动态照片… / Waiting for Android upload..."
            )
            self.isSuccess = false
            self.isError = false
            self.status = "接收服务已开启！请用安卓浏览器扫描二维码并选择动态照片原图（同一 Wi-Fi 或连本机热点均可）。\nUpload server running! Scan QR on Android browser to send a Motion Photo."
        } catch {
            setError(error.localizedDescription)
        }
    }

    // MARK: - Active Direct Session Controls

    func selectEndpoint(index: Int) {
        guard var session = activeSession, session.endpoints.indices.contains(index) else { return }
        session.selectedEndpointIndex = index
        activeSession = session
    }

    func copySessionURL() {
        guard let url = activeSession?.shareURL else { return }
        UIPasteboard.general.string = url
        copiedLinkToast = true
        Task {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            copiedLinkToast = false
        }
    }

    func stopDirectServer() {
        httpServer?.stop()
        httpServer = nil
        activeSession = nil
        UIApplication.shared.isIdleTimerDisabled = false
        if let dir = sessionTempDir {
            try? FileManager.default.removeItem(at: dir)
            sessionTempDir = nil
        }
    }

    func stopDirectServerWithNotice() {
        stopDirectServer()
        status = "已停止局域网传输服务。\nLocal transfer server stopped."
        isError = false
    }

    // MARK: - Modes 3 & 4: PC <-> iPhone Two-Way Bridge

    func handleIncomingURL(_ url: URL) {
        activeTab = .pcBridge
        onDeepLinkRequested?()
        if url.scheme == "livephotostudio",
           let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
           let manifest = components.queryItems?.first(where: { $0.name == "manifest" })?.value {
            Task { await importFromManifestURL(manifest) }
            return
        }
        Task { await importFromScannedString(url.absoluteString) }
    }

    func startScan(for purpose: ScanPurpose) {
        stopDirectServer()
        scanPurpose = purpose
        isScanning = true
    }

    func handleScannedCode(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        switch scanPurpose {
        case .receiveFromPC:
            Task { await importFromScannedString(trimmed) }
        case .sendToPC:
            uploadTargetBaseURL = trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            Task { await prepareAndOpenPCLivePhotoPicker() }
        }
    }

    func handlePickedAsset(_ assetId: String?) {
        guard let assetId else { return }
        switch pickerPurpose {
        case .sendToAndroidDirect:
            Task { await buildAndServeAndroidMotionPhoto(localIdentifier: assetId) }
        case .sendToPC:
            Task { await sendPickedAssetToPC(localIdentifier: assetId) }
        }
    }

    private func prepareAndOpenPCLivePhotoPicker() async {
        let auth = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard auth == .authorized || auth == .limited else {
            setError("需要相册读取权限才能导出实况原画（.HEIC + .MOV），请在系统设置中允许访问照片。\nPhotos read permission required to export unmodified Live Photos.")
            return
        }
        pickerPurpose = .sendToPC
        isPickingPhoto = true
    }

    func sendPickedAssetToPC(localIdentifier: String) async {
        guard !isBusy else { return }
        isBusy = true
        isSuccess = false
        isError = false
        status = "正在从相册导出实况照片原件（.HEIC + .MOV）…\nExporting unmodified Live Photo pair..."
        defer { isBusy = false }

        do {
            let result = try await pcClient.uploadLivePhotoPair(
                localIdentifier: localIdentifier,
                targetBaseURL: uploadTargetBaseURL,
                onProgress: { [weak self] message, thumbData in
                    Task { @MainActor [weak self] in
                        self?.status = message
                        if let thumbData {
                            self?.previewImage = UIImage(data: thumbData)
                        }
                    }
                }
            )

            isSuccess = true
            isError = false
            status = result.sentCompletePair
                ? "已无线发送完整 iPhone 实况原件（\(result.fileCount) 个文件）！\n电脑端将自动转成安卓动态照片并弹出扫码二维码。"
                : "已发送原画视频到电脑工作台！\nSent original video to LivePhoto Studio."
        } catch let error as CompanionError {
            setError(error.localizedDescription)
        } catch {
            setError("发送失败：\(error.localizedDescription)\n请确认手机与电脑在同一 Wi-Fi。")
        }
    }

    func importFromScannedString(_ raw: String) async {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if let url = URL(string: trimmed), url.scheme == "livephotostudio" {
            handleIncomingURL(url)
            return
        }
        guard let manifestURL = pcClient.resolveManifestURL(from: trimmed) else {
            setError("传输链接无效 / Invalid transfer URL.")
            return
        }
        await importFromManifestURL(manifestURL)
    }

    func importFromManifestURL(_ urlString: String) async {
        guard !isBusy else { return }
        guard URL(string: urlString) != nil else {
            setError("传输链接无效 / Invalid transfer URL.")
            return
        }

        stopDirectServer()
        isBusy = true
        isSuccess = false
        isError = false
        status = "正在从电脑下载 4K 封面与实况视频…\nDownloading Live Photo from computer..."
        defer { isBusy = false }

        do {
            let result = try await pcClient.downloadAndSaveLivePhoto(
                from: urlString,
                onStatus: { [weak self] message in
                    Task { @MainActor [weak self] in
                        self?.status = message
                    }
                }
            )
            if let data = result.previewJPEGData {
                previewImage = UIImage(data: data)
            }
            isSuccess = true
            isError = false
            status = "已成功存入相册：「\(result.title)」\n现在可以直接在相册或锁屏设为动态壁纸！\nSaved as a real Live Photo in Photos."
            onImportedLivePhoto?(result.title, .fromPC, result.previewJPEGData, 0)
        } catch let error as CompanionError {
            setError(error.localizedDescription)
        } catch {
            setError("导入失败：\(error.localizedDescription)\n请确认手机与电脑在同一 Wi-Fi，且电脑防火墙已允许专用网络。")
        }
    }

    // MARK: - Helpers

    func openPhotosApp() {
        if let url = URL(string: "photos-redirect://") {
            UIApplication.shared.open(url)
        }
    }

    private func setError(_ message: String) {
        isSuccess = false
        isError = true
        status = message
    }
}
