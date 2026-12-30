import Foundation
import Photos
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Main-actor MVVM state machine coordinating all four Live Photo transfer modes.
///
/// Media conversion, PhotoKit I/O, network discovery, local HTTP serving, and PC transfers are
/// delegated to protocol-typed dependencies so every layer remains decoupled and testable.
@MainActor
final class BridgeViewModel: ObservableObject {
    // MARK: - Published UI State

    @Published var activeTab: BridgeTab = .directAndroid
    @Published var status: String = L10n.tr("transfer.initialStatus")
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

    let anywhere = AnywhereTransfer()

    // MARK: - Cross-Tab Callbacks

    var onDeepLinkRequested: (() -> Void)?
    /// Received Android photos become wallpapers. Off keeps the photo and the video as they were sent.
    @Published var fitsLockScreen = UserDefaults.standard.object(forKey: "fitsLockScreen") as? Bool ?? true {
        didSet { UserDefaults.standard.set(fitsLockScreen, forKey: "fitsLockScreen") }
    }
    var onImportedLivePhoto: ((String, RecentItemKind, Data?, Double, Bool) -> Void)?

    // MARK: - Dependencies & Session Handles

    private let exporter: any LivePhotoExporting
    private let assembler: any LivePhotoAssembling
    private let pcClient: any PCBridgeClientProtocol
    private let networkDiscovery: any NetworkEndpointDiscovering
    private let serverFactory: LocalHTTPServerFactory

    private var httpServer: (any LocalHTTPServing)?
    private var sessionTempDir: URL?
    private var timeLimit: Task<Void, Never>?

    /// Sharing ends by itself, as on the Mac and Windows, so a forgotten session does not stay open.
    private static let sessionLimitSec: UInt64 = 600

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
            setError(L10n.tr("error.photosReadDenied"))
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
        status = L10n.tr("status.extractingAndroid")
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

            status = L10n.tr("status.exportingPair")
            let pair = try await exporter.exportUnmodifiedLivePhoto(
                localIdentifier: localIdentifier,
                to: workDir
            )

            status = L10n.tr("status.remuxingAndroid")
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
                        session.lastEventText = L10n.tr("status.androidDownloaded", session.transferCount)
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
            startTimeLimit()
            self.sessionTempDir = workDir
            committedWorkDir = true
            self.previewImage = UIImage(data: built.previewJPEGData)
            UIApplication.shared.isIdleTimerDisabled = true

            let sizeMB = String(format: "%.1f MB", Double(built.fileSizeBytes) / (1024.0 * 1024.0))
            let readyMsg = L10n.tr("status.androidReady", sizeMB)
            self.activeSession = ActiveDirectSession(
                kind: .serveToAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: built.filename,
                transferCount: 0,
                lastEventText: L10n.tr("status.waitingAndroidDownload")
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
        anywhere.offered = AnywhereTransfer.Pair(photo: photoURL, movie: movURL, title: title)

        let endpoints = networkDiscovery.availableIPv4Endpoints()
        guard !endpoints.isEmpty else {
            setError(CompanionError.noLocalNetwork.localizedDescription)
            return
        }

        guard FileManager.default.fileExists(atPath: photoURL.path),
              FileManager.default.fileExists(atPath: movURL.path) else {
            setError(L10n.tr("error.cachedPairMissing"))
            return
        }

        isBusy = true
        isSuccess = false
        isError = false
        status = L10n.tr("status.packagingLocalAndroid", title)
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
                        session.lastEventText = L10n.tr("status.androidDownloaded", session.transferCount)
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
            startTimeLimit()
            self.sessionTempDir = workDir
            committedWorkDir = true
            self.previewImage = UIImage(data: built.previewJPEGData)
            UIApplication.shared.isIdleTimerDisabled = true

            let sizeMB = String(format: "%.1f MB", Double(built.fileSizeBytes) / (1024.0 * 1024.0))
            let readyMsg = L10n.tr("status.androidLocalReady", title, sizeMB)
            self.activeSession = ActiveDirectSession(
                kind: .serveToAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: built.filename,
                transferCount: 0,
                lastEventText: L10n.tr("status.waitingAndroidDownload")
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
            setError(L10n.tr("error.photosAddDenied"))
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
        status = L10n.tr("status.startingReceive")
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
                        self?.status = L10n.tr("status.receivedConverting", filename)
                        if var session = self?.activeSession {
                            session.lastEventText = L10n.tr("status.convertingItem", filename)
                            self?.activeSession = session
                        }
                    }

                    do {
                        let imported = try await assembler.importAndroidUploadAsLivePhoto(
                            uploadedFileURL: fileURL,
                            originalFilename: filename,
                            fitsLockScreen: await self?.fitsLockScreen ?? true
                        )
                        await MainActor.run { [weak self] in
                            guard let self else { return }
                            self.previewImage = imported.previewJPEGData.flatMap(UIImage.init(data:))
                            self.isSuccess = true
                            self.isError = false
                            let durStr = String(format: "%.1fs", imported.durationSec)
                            let msg = L10n.tr("status.savedFromAndroid", imported.title, durStr)
                            self.status = msg
                            if var session = self.activeSession, session.kind == .receiveFromAndroid {
                                session.transferCount += 1
                                session.lastEventText = imported.wallpaperReady
                                    ? L10n.tr("status.savedAndroidCount", session.transferCount)
                                    : L10n.tr("status.savedPhotosOnly")
                                self.activeSession = session
                            }
                            self.onImportedLivePhoto?(imported.title, .fromAndroid, imported.previewJPEGData, imported.durationSec, imported.wallpaperReady)
                        }
                        return (true, L10n.tr("status.savedAndroidShort"))
                    } catch {
                        let errText = error.localizedDescription
                        await MainActor.run { [weak self] in
                            self?.setError(errText)
                            if var session = self?.activeSession {
                                session.lastEventText = L10n.tr("status.androidUploadFailed")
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
            startTimeLimit()
            UIApplication.shared.isIdleTimerDisabled = true
            self.activeSession = ActiveDirectSession(
                kind: .receiveFromAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: "",
                transferCount: 0,
                lastEventText: L10n.tr("status.waitingAndroidUpload")
            )
            self.isSuccess = false
            self.isError = false
            self.status = L10n.tr("status.receiveRunning")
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

    private func startTimeLimit() {
        timeLimit?.cancel()
        timeLimit = Task { [weak self] in
            try? await Task.sleep(nanoseconds: Self.sessionLimitSec * 1_000_000_000)
            // A file on its way may still finish.
            while !Task.isCancelled, self?.httpServer?.isTransferring == true {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
            }
            guard !Task.isCancelled, let self else { return }
            self.stopDirectServer()
            self.status = L10n.tr("status.serverExpired")
            self.isError = false
        }
    }

    func stopDirectServer() {
        timeLimit?.cancel()
        timeLimit = nil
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
        status = L10n.tr("status.serverStopped")
        isError = false
    }

    // MARK: - Modes 3 & 4: PC <-> iPhone Two-Way Bridge

    /// A file from the share sheet of another app. iOS puts a copy of it into this app's Inbox.
    private func openFile(_ file: URL) {
        activeTab = .anywhere
        onDeepLinkRequested?()
        let isVideo = UTType(filenameExtension: file.pathExtension)?.conforms(to: .audiovisualContent) ?? false
        Task { await anywhere.importFile(file, isVideo: isVideo) }
    }

    func handleIncomingURL(_ url: URL) {
        if url.isFileURL {
            openFile(url)
            return
        }
        activeTab = .pcBridge
        onDeepLinkRequested?()
        if url.scheme == "livephotostudio",
           let components = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            if url.host == "upload",
               let target = components.queryItems?.first(where: { $0.name == "url" })?.value {
                uploadTargetBaseURL = target.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
                Task { await prepareAndOpenPCLivePhotoPicker() }
                return
            }
            if let manifest = components.queryItems?.first(where: { $0.name == "manifest" })?.value {
                Task { await importFromManifestURL(manifest) }
                return
            }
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
        // Such a code is clear by itself, whichever button opened the camera.
        if isP2pCode(text: trimmed) {
            activeTab = .anywhere
            scanPurpose = .receiveAnywhere
        }
        switch scanPurpose {
        case .receiveFromPC:
            Task { await importFromScannedString(trimmed) }
        case .sendToPC:
            uploadTargetBaseURL = trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            Task { await prepareAndOpenPCLivePhotoPicker() }
        case .receiveAnywhere:
            Task { await anywhere.receive(code: trimmed) }
        }
    }

    func handlePickedAssets(_ assetIds: [String]) {
        guard let assetId = assetIds.first else { return }
        switch pickerPurpose {
        case .sendToAndroidDirect:
            Task { await buildAndServeAndroidMotionPhoto(localIdentifier: assetId) }
        case .sendToPC:
            Task { await sendPickedAssetToPC(localIdentifier: assetId) }
        case .sendAnywhere:
            Task { await anywhere.send(assetIDs: assetIds) }
        }
    }

    private func prepareAndOpenPCLivePhotoPicker() async {
        await openPicker(for: .sendToPC)
    }

    func pickForAnywhere() async {
        stopDirectServer()
        await openPicker(for: .sendAnywhere)
    }

    private func openPicker(for purpose: PickerPurpose) async {
        let auth = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard auth == .authorized || auth == .limited else {
            setError(L10n.tr("error.photosReadDenied"))
            return
        }
        pickerPurpose = purpose
        isPickingPhoto = true
    }

    func sendPickedAssetToPC(localIdentifier: String) async {
        guard !isBusy else { return }
        isBusy = true
        isSuccess = false
        isError = false
        status = L10n.tr("status.exportingToPC")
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
                ? L10n.tr("status.sentPairToPC", result.fileCount)
                : L10n.tr("status.sentVideoToPC")
        } catch let error as CompanionError {
            setError(error.localizedDescription)
        } catch {
            setError(L10n.tr("error.sendFailed", error.localizedDescription))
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
            setError(L10n.tr("error.invalidURL"))
            return
        }
        await importFromManifestURL(manifestURL)
    }

    func importFromManifestURL(_ urlString: String) async {
        guard !isBusy else { return }
        guard URL(string: urlString) != nil else {
            setError(L10n.tr("error.invalidURL"))
            return
        }

        stopDirectServer()
        isBusy = true
        isSuccess = false
        isError = false
        status = L10n.tr("status.downloadingFromPC")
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
            status = L10n.tr("status.savedFromPC", result.title)
            onImportedLivePhoto?(result.title, .fromPC, result.previewJPEGData, 0, true)
        } catch let error as CompanionError {
            setError(error.localizedDescription)
        } catch {
            setError(L10n.tr("error.importFailed", error.localizedDescription))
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
