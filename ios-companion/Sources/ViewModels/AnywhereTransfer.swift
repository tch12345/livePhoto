import Foundation
import Network
import Photos
import UIKit

/// Sends to and receives from another device on any network. The transfer itself is in the Rust core (`livephoto-p2p`).
@MainActor
final class AnywhereTransfer: ObservableObject {
    enum Step: Equatable {
        case idle
        case busy(String)
        /// The other device needs this code.
        case code(String)
        /// A remembered device has to join.
        case waitingFor(device: String, isSending: Bool)
        /// The sender decides whether both screens show the same digits.
        case compare(device: String, digits: String)
        case waiting(digits: String)
        case moving(done: Double, isRelayed: Bool)
        case done(String)
        case failed(String)
    }

    struct Pair {
        let photo: URL
        let movie: URL
        let title: String
    }

    private struct Arrival {
        let kind: P2pKind
        let title: String
        let files: [URL]
    }

    @Published private(set) var step = Step.idle
    /// The Live Photo the user wanted to send when this page was opened.
    @Published var offered: Pair?
    /// Something arrived and could not be saved yet. It is kept until it was, or until the next transfer.
    @Published private(set) var canSaveAgain = false

    /// The devices that may receive without comparing the digits.
    @Published private(set) var devices: [P2pDevice] = []

    /// The remembered device the next thing goes to. Without one there is a new code.
    var receiver: P2pDevice?

    var onSaved: ((ImportedLivePhotoResult) -> Void)?
    var onVideo: ((URL, String) -> Void)?

    private let exporter: any LivePhotoExporting
    private let assembler: any LivePhotoAssembling
    private var session: P2pSession?
    private var arrival: Arrival?
    private var isSending = false
    private var folder: URL?
    /// Counts the transfers, so a late event of an older one is ignored.
    private var run = 0
    private let network = NWPathMonitor()
    private var background = UIBackgroundTaskIdentifier.invalid

    init(exporter: any LivePhotoExporting = LivePhotoExporter(), assembler: any LivePhotoAssembling = LivePhotoAssembler()) {
        self.exporter = exporter
        self.assembler = assembler
        devices = rememberedP2pDevices(devicesFile: Self.me.devicesFile)
        // From Wi-Fi to 5G or back: iOS does not tell the Rust core in every case.
        network.pathUpdateHandler = { [weak self] _ in
            MainActor.assumeIsolated { self?.session?.networkChanged() }
        }
        network.start(queue: .main)
    }

    deinit {
        network.cancel()
    }

    /// The folder stays out of backups, because the file holds the secrets shared with the remembered devices.
    private static let me: P2pMe = {
        var folder = URL.applicationSupportDirectory.appendingPathComponent("anywhere", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        return P2pMe(name: UIDevice.current.model, devicesFile: folder.appendingPathComponent("devices.json").path)
    }()

    func forget(_ device: P2pDevice) {
        do {
            try forgetP2pDevice(devicesFile: Self.me.devicesFile, id: device.id)
        } catch {
            fail(error)
        }
        devices = rememberedP2pDevices(devicesFile: Self.me.devicesFile)
    }

    var isActive: Bool {
        switch step {
        case .idle, .done, .failed: return false
        default: return true
        }
    }

    // MARK: Sending

    func send(assetID: String) async {
        await send { folder, exporter in
            guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [assetID], options: nil).firstObject else {
                throw CompanionError.photoLibrary(L10n.tr("error.assetUnreadable"))
            }
            let resources = PHAssetResource.assetResources(for: asset)
            if asset.mediaType == .video {
                guard let video = resources.first(where: { $0.type == .fullSizeVideo }) ?? resources.first(where: { $0.type == .video }) else {
                    throw CompanionError.photoLibrary(L10n.tr("error.noExportableMedia"))
                }
                let options = PHAssetResourceRequestOptions()
                options.isNetworkAccessAllowed = true
                let name = video.originalFilename as NSString
                let file = folder.appendingPathComponent("video").appendingPathExtension(name.pathExtension)
                try await exporter.writeAssetResource(video, to: file, options: options)
                return ([P2pOffer(kind: .video, paths: [file.path])], name.deletingPathExtension)
            }
            let pair = try await exporter.exportUnmodifiedLivePhoto(localIdentifier: assetID, to: folder)
            let name = resources.first(where: { $0.type == .photo })?.originalFilename ?? pair.photoURL.lastPathComponent
            let title = (name as NSString).deletingPathExtension
            return (try await Self.offers(photo: pair.photoURL, movie: pair.videoURL, folder: folder, exporter: exporter), title)
        }
    }

    func send(_ pair: Pair) async {
        await send { folder, exporter in
            (try await Self.offers(photo: pair.photo, movie: pair.movie, folder: folder, exporter: exporter), pair.title)
        }
    }

    /// The pair for iPhones and computers, and one JPEG with the video inside for Android.
    private static func offers(photo: URL, movie: URL, folder: URL, exporter: any LivePhotoExporting) async throws -> [P2pOffer] {
        let android = try await exporter.convertLivePhotoToAndroidMotionPhoto(photoURL: photo, movURL: movie, outputDir: folder)
        return [
            P2pOffer(kind: .livePhoto, paths: [photo.path, movie.path]),
            P2pOffer(kind: .motionPhoto, paths: [android.outputURL.path]),
        ]
    }

    private func send(_ prepare: (URL, any LivePhotoExporting) async throws -> ([P2pOffer], String)) async {
        let mine = begin(L10n.tr("anywhere.preparing"), isSending: true)
        do {
            let folder = try newFolder()
            let (offers, title) = try await prepare(folder, exporter)
            guard mine == run else {
                try? FileManager.default.removeItem(at: folder)
                return
            }
            session = try startP2pSend(offers: offers, title: title, me: Self.me, to: receiver?.id, observer: Listener(self, mine))
        } catch {
            if mine == run { fail(error) }
        }
    }

    // MARK: Receiving

    func receive(code: String) async {
        await receive(from: .code(code: code.trimmingCharacters(in: .whitespacesAndNewlines)))
    }

    func receive(from device: P2pDevice) async {
        await receive(from: .device(id: device.id))
    }

    private func receive(from source: P2pSource) async {
        let mine = begin(L10n.tr("anywhere.connecting"), isSending: false)
        let access = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard mine == run else { return }
        do {
            guard access == .authorized || access == .limited else {
                throw CompanionError.photoLibrary(L10n.tr("error.photosAddDenied"))
            }
            session = try startP2pReceive(
                from: source, folder: try newFolder().path,
                me: Self.me, accepts: [.livePhoto, .motionPhoto, .video], observer: Listener(self, mine)
            )
        } catch {
            fail(error)
        }
    }

    /// Also for a file another app handed over. The file belongs to this app.
    func importFile(_ file: URL, isVideo: Bool) async {
        let mine = begin(L10n.tr("anywhere.saving"), isSending: false)
        do {
            let own = try newFolder().appendingPathComponent(file.lastPathComponent)
            try FileManager.default.moveItem(at: file, to: own)
            arrival = Arrival(kind: isVideo ? .video : .motionPhoto, title: own.deletingPathExtension().lastPathComponent, files: [own])
            await save(mine)
        } catch {
            fail(error)
        }
    }

    func saveAgain() async {
        await save(run)
    }

    private func save(_ mine: Int) async {
        guard let arrival else { return }
        step = .busy(L10n.tr("anywhere.saving"))
        canSaveAgain = false
        do {
            switch arrival.kind {
            case .livePhoto:
                let (photo, movie) = (arrival.files[0], arrival.files[1])
                // Before saving, because Photos has no way back to these files.
                let report = try? await LivePhotoChecker.check(photoURL: photo, movieURL: movie)
                let length = (try? await VideoStudioEngine().probeVideo(url: movie))?.durationSec ?? 0
                try await PHPhotoLibrary.shared().performChanges {
                    let request = PHAssetCreationRequest.forAsset()
                    request.addResource(with: .photo, fileURL: photo, options: nil)
                    request.addResource(with: .pairedVideo, fileURL: movie, options: nil)
                }
                onSaved?(ImportedLivePhotoResult(
                    previewJPEGData: ImageEncoder.makePreviewJPEG(from: photo, maxPixelSize: 1200), title: arrival.title,
                    durationSec: length, wallpaperReady: report?.ready ?? false
                ))
            case .motionPhoto:
                let fits = UserDefaults.standard.object(forKey: "fitsLockScreen") as? Bool ?? true
                onSaved?(try await assembler.importAndroidUploadAsLivePhoto(
                    uploadedFileURL: arrival.files[0], originalFilename: arrival.title + ".jpg", fitsLockScreen: fits
                ))
            case .video:
                // The Studio owns its working copy, and this folder is deleted.
                let copy = FileManager.default.temporaryDirectory
                    .appendingPathComponent("lp-anywhere-\(UUID().uuidString)").appendingPathExtension(arrival.files[0].pathExtension)
                try FileManager.default.moveItem(at: arrival.files[0], to: copy)
                onVideo?(copy, arrival.title)
            }
            guard mine == run else { return }
            end(.done(L10n.tr(arrival.kind == .video ? "anywhere.openedVideo" : "anywhere.saved", arrival.title)))
        } catch {
            guard mine == run else { return }
            canSaveAgain = true
            step = .failed(error.localizedDescription)
            release()
        }
    }

    // MARK: While it runs

    func answer(_ allow: Bool, remember: Bool = false) {
        session?.answer(allow: allow, remember: remember)
        step = .busy(L10n.tr("anywhere.preparing"))
    }

    func stop() {
        run += 1
        end(.idle)
    }

    fileprivate func handle(_ event: P2pEvent, of transfer: Int) {
        guard transfer == run else { return }
        switch event {
        case .waiting(let ticket, _): step = .code(ticket)
        case .waitingFor(let device): step = .waitingFor(device: device, isSending: isSending)
        case .pairingRequest(let device, let digits): step = .compare(device: device, digits: digits)
        case .waitingForSender(let digits): step = .waiting(digits: digits)
        case .transferring(let done, let total, let link):
            step = .moving(done: Double(done) / Double(max(total, 1)), isRelayed: link == .relay)
        case .completed(let kind, let title, let paths):
            devices = rememberedP2pDevices(devicesFile: Self.me.devicesFile)
            guard !isSending else { return end(.done(L10n.tr("anywhere.sent"))) }
            arrival = Arrival(kind: kind, title: title.isEmpty ? "Live Photo" : title, files: paths.map(URL.init(fileURLWithPath:)))
            Task { await save(transfer) }
        case .failed(let code): end(.failed(Self.words(for: code)))
        case .cancelled: end(.idle)
        }
    }

    private func begin(_ text: String, isSending: Bool) -> Int {
        stop()
        self.isSending = isSending
        step = .busy(text)
        UIApplication.shared.isIdleTimerDisabled = true
        // Some seconds in another app, for example to send the code to a friend.
        background = UIApplication.shared.beginBackgroundTask { [weak self] in
            MainActor.assumeIsolated { self?.endBackground() }
        }
        return run
    }

    private func newFolder() throws -> URL {
        let new = FileManager.default.temporaryDirectory.appendingPathComponent("lp-anywhere-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: new, withIntermediateDirectories: true)
        folder = new
        return new
    }

    private func fail(_ error: Error) {
        if case P2pError.CannotStart(let code) = error {
            end(.failed(Self.words(for: code)))
        } else {
            end(.failed(error.localizedDescription))
        }
    }

    private func end(_ last: Step) {
        step = last
        canSaveAgain = false
        arrival = nil
        session?.stop()
        session = nil
        if let folder { try? FileManager.default.removeItem(at: folder) }
        folder = nil
        release()
    }

    private func release() {
        UIApplication.shared.isIdleTimerDisabled = false
        endBackground()
    }

    private func endBackground() {
        guard background != .invalid else { return }
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }

    private static func words(for code: String) -> String {
        L10n.tr(problems[code] ?? "error.p2p.interrupted")
    }

    /// Every `Problem` of `livephoto-p2p`.
    private static let problems = [
        "invalid_code": "error.p2p.invalid_code",
        "offline": "error.p2p.offline",
        "unreachable": "error.p2p.unreachable",
        "expired": "error.p2p.expired",
        "refused": "error.p2p.refused",
        "declined": "error.p2p.declined",
        "no_answer": "error.p2p.no_answer",
        "unsupported": "error.p2p.unsupported",
        "unreadable": "error.p2p.unreadable",
        "too_large": "error.p2p.too_large",
        "storage": "error.p2p.storage",
        "damaged": "error.p2p.damaged",
        "absent": "error.p2p.absent",
        "interrupted": "error.p2p.interrupted",
    ]
}

/// Rust calls this on a thread of its own.
private final class Listener: P2pObserver, @unchecked Sendable {
    private weak var transfer: AnywhereTransfer?
    private let run: Int

    init(_ transfer: AnywhereTransfer, _ run: Int) {
        self.transfer = transfer
        self.run = run
    }

    func onEvent(event: P2pEvent) {
        // The queue keeps the order; tasks need not.
        DispatchQueue.main.async { [weak transfer, run] in
            MainActor.assumeIsolated { transfer?.handle(event, of: run) }
        }
    }
}
