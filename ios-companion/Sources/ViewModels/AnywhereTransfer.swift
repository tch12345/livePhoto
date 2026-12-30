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
        /// A remembered device is called, which needs the app open there.
        case waitingFor(device: String)
        /// Somebody has to accept it there.
        case waitingForAccept(device: String)
        /// The sender decides whether both screens show the same digits.
        case compare(device: String, digits: String)
        case waiting(digits: String)
        case moving(Movement)
        case done(String)
        case failed(String)
    }

    struct Movement: Equatable {
        let done: Double
        let item: Int
        let count: Int
        let isRelayed: Bool

        var text: String {
            let percent = L10n.tr(isRelayed ? "anywhere.relayed" : "anywhere.direct", Int(done * 100))
            return count > 1 ? L10n.tr("anywhere.itemOf", item, count, percent) : percent
        }
    }

    /// A remembered device wants to send something to this one.
    enum Call: Equatable {
        case digits(String)
        case question(device: String, title: String, count: Int)
        case working
        case moving(Movement)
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

    /// Shown above everything else, until it is answered and done.
    @Published private(set) var call: Call?
    /// What a call has brought, in one line.
    @Published private(set) var callNews: String?

    /// The remembered devices.
    @Published private(set) var devices: [P2pDevice] = []

    /// The remembered device the next thing goes to. Without one there is a new code.
    var receiver: P2pDevice?

    var onSaved: ((ImportedLivePhotoResult) -> Void)?
    var onVideo: ((URL, String) -> Void)?

    private let exporter: any LivePhotoExporting
    private let assembler: any LivePhotoAssembling
    private var session: P2pSession?
    private var arrivals: [Arrival] = []
    private var sentCount = 0
    private var inbox: P2pInbox?
    private var called: [Arrival] = []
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
            MainActor.assumeIsolated {
                self?.session?.networkChanged()
                self?.inbox?.networkChanged()
            }
        }
        network.start(queue: .main)
        // iOS stops the network of an app in the background, so nobody could call it there.
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(openInbox), name: UIApplication.didBecomeActiveNotification, object: nil)
        center.addObserver(self, selector: #selector(closeInbox), name: UIApplication.didEnterBackgroundNotification, object: nil)
    }

    deinit {
        network.cancel()
        inbox?.end()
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

    func setAcceptsAll(_ device: P2pDevice, _ acceptsAll: Bool) {
        do {
            try setP2pAcceptsAll(devicesFile: Self.me.devicesFile, id: device.id, acceptsAll: acceptsAll)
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

    func send(assetIDs: [String]) async {
        await send { folder, exporter in
            var items: [P2pItem] = []
            for (number, id) in assetIDs.enumerated() {
                try Task.checkCancellation()
                // Every item has a folder of its own, because names repeat.
                let own = folder.appendingPathComponent("\(number)", isDirectory: true)
                try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
                items.append(try await Self.item(assetID: id, folder: own, exporter: exporter))
            }
            return items
        }
    }

    func send(_ pair: Pair) async {
        await send { folder, exporter in
            let offers = try await Self.offers(photo: pair.photo, movie: pair.movie, folder: folder, exporter: exporter)
            return [P2pItem(title: pair.title, offers: offers)]
        }
    }

    private static func item(assetID: String, folder: URL, exporter: any LivePhotoExporting) async throws -> P2pItem {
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
            return P2pItem(title: name.deletingPathExtension, offers: [P2pOffer(kind: .video, paths: [file.path])])
        }
        let pair = try await exporter.exportUnmodifiedLivePhoto(localIdentifier: assetID, to: folder)
        let name = resources.first(where: { $0.type == .photo })?.originalFilename ?? pair.photoURL.lastPathComponent
        let offers = try await offers(photo: pair.photoURL, movie: pair.videoURL, folder: folder, exporter: exporter)
        return P2pItem(title: (name as NSString).deletingPathExtension, offers: offers)
    }

    /// The pair for iPhones and computers, and one JPEG with the video inside for Android.
    private static func offers(photo: URL, movie: URL, folder: URL, exporter: any LivePhotoExporting) async throws -> [P2pOffer] {
        let android = try await exporter.convertLivePhotoToAndroidMotionPhoto(photoURL: photo, movURL: movie, outputDir: folder)
        return [
            P2pOffer(kind: .livePhoto, paths: [photo.path, movie.path]),
            P2pOffer(kind: .motionPhoto, paths: [android.outputURL.path]),
        ]
    }

    private func send(_ prepare: (URL, any LivePhotoExporting) async throws -> [P2pItem]) async {
        let mine = begin(L10n.tr("anywhere.preparing"), isSending: true)
        do {
            let folder = try newFolder()
            let items = try await prepare(folder, exporter)
            guard mine == run else {
                try? FileManager.default.removeItem(at: folder)
                return
            }
            sentCount = items.count
            session = try startP2pSend(items: items, me: Self.me, to: receiver?.id, observer: Listener(self, mine))
        } catch {
            if mine == run { fail(error) }
        }
    }

    // MARK: Receiving

    func receive(code: String) async {
        let mine = begin(L10n.tr("anywhere.connecting"), isSending: false)
        let access = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard mine == run else { return }
        do {
            guard access == .authorized || access == .limited else {
                throw CompanionError.photoLibrary(L10n.tr("error.photosAddDenied"))
            }
            session = try startP2pReceive(
                code: code.trimmingCharacters(in: .whitespacesAndNewlines), folder: try newFolder().path,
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
            arrivals = [Arrival(kind: isVideo ? .video : .motionPhoto, title: own.deletingPathExtension().lastPathComponent, files: [own])]
            await saveAll(mine)
        } catch {
            fail(error)
        }
    }

    func saveAgain() async {
        await saveAll(run)
    }

    /// Everything that has arrived. `problem` is why the rest did not.
    private func saveAll(_ mine: Int, problem: String? = nil) async {
        guard !arrivals.isEmpty else { return end(.failed(problem ?? L10n.tr("error.p2p.interrupted"))) }
        step = .busy(L10n.tr("anywhere.saving"))
        canSaveAgain = false
        let opensStudio = arrivals.count == 1 && arrivals[0].kind == .video
        let count = arrivals.count
        do {
            var last = ""
            while let next = arrivals.first {
                last = next.title
                try await save(next, opensStudio: opensStudio)
                guard mine == run else { return }
                arrivals.removeFirst()
            }
            if let problem { return end(.failed(L10n.tr("anywhere.savedSome", count, problem))) }
            let one = L10n.tr(opensStudio ? "anywhere.openedVideo" : "anywhere.saved", last)
            end(.done(count == 1 ? one : L10n.tr("anywhere.savedMany", count)))
        } catch {
            guard mine == run else { return }
            canSaveAgain = true
            step = .failed(error.localizedDescription)
            release()
        }
    }

    private func save(_ arrival: Arrival, opensStudio: Bool) async throws {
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
        case .video where opensStudio:
            // The Studio owns its working copy, and this folder is deleted.
            let copy = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-anywhere-\(UUID().uuidString)").appendingPathExtension(arrival.files[0].pathExtension)
            try FileManager.default.moveItem(at: arrival.files[0], to: copy)
            onVideo?(copy, arrival.title)
        case .video:
            let file = arrival.files[0]
            try await PHPhotoLibrary.shared().performChanges {
                PHAssetCreationRequest.forAsset().addResource(with: .video, fileURL: file, options: nil)
            }
        }
    }

    // MARK: Called by a remembered device

    @objc private func openInbox() {
        guard inbox == nil else { return }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("lp-inbox", isDirectory: true)
        // Without it nobody can call, and everything else still works.
        inbox = try? startP2pInbox(
            folder: folder.path, me: Self.me, accepts: [.livePhoto, .motionPhoto, .video], observer: Listener(self, nil)
        )
    }

    @objc private func closeInbox() {
        // A transfer at work gets the few seconds that iOS gives.
        guard call == nil else { return }
        inbox?.end()
        inbox = nil
    }

    func answerCall(_ allow: Bool, always: Bool = false) {
        // It may have ended a moment before the tap.
        guard case .question = call else { return }
        inbox?.answer(allow: allow, always: always)
        call = allow ? .working : nil
    }

    func stopCall() {
        inbox?.stop()
        call = nil
    }

    func forgetCallNews() {
        callNews = nil
    }

    fileprivate func handleCall(_ event: P2pEvent) {
        switch event {
        case .waitingForSender(let digits): call = .digits(digits)
        case .incoming(let device, let title, let count): call = .question(device: device, title: title, count: Int(count))
        case .transferring:
            UIApplication.shared.isIdleTimerDisabled = true
            // What arrives without a question must not get in the way.
            if call != nil { call = .moving(Self.movement(event)) }
        case .arrived(let kind, let title, let paths): called.append(Self.arrival(kind, title, paths))
        case .completed: Task { await endCall(problem: nil) }
        // "No" was said here, or nobody saw the question.
        case .failed(let code): Task { await endCall(problem: call == nil || code == "declined" ? nil : Self.words(for: code)) }
        case .cancelled: Task { await endCall(problem: nil) }
        default: break
        }
    }

    private func endCall(problem: String?) async {
        let (got, news) = (called, problem)
        called = []
        if !isActive { UIApplication.shared.isIdleTimerDisabled = false }
        if !got.isEmpty, call != nil { call = .working }
        var saved = 0
        var reason = news
        for one in got {
            do {
                let access = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
                guard access == .authorized || access == .limited else {
                    throw CompanionError.photoLibrary(L10n.tr("error.photosAddDenied"))
                }
                try await save(one, opensStudio: false)
                saved += 1
                try? FileManager.default.removeItem(at: one.files[0].deletingLastPathComponent())
            } catch {
                // Kept for the next call, so nothing that has arrived is lost.
                called.append(one)
                reason = error.localizedDescription
            }
        }
        call = nil
        devices = rememberedP2pDevices(devicesFile: Self.me.devicesFile)
        let text = saved == 1 ? L10n.tr("anywhere.saved", got[0].title) : L10n.tr("anywhere.savedMany", saved)
        if let reason {
            callNews = saved == 0 ? reason : L10n.tr("anywhere.savedSome", saved, reason)
        } else if saved > 0 {
            callNews = text
        }
        if UIApplication.shared.applicationState == .background { closeInbox() }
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
        case .waitingFor(let device): step = .waitingFor(device: device)
        case .waitingForAccept(let device): step = .waitingForAccept(device: device)
        case .pairingRequest(let device, let digits): step = .compare(device: device, digits: digits)
        case .waitingForSender(let digits): step = .waiting(digits: digits)
        case .transferring: step = .moving(Self.movement(event))
        case .arrived(let kind, let title, let paths): arrivals.append(Self.arrival(kind, title, paths))
        case .completed:
            devices = rememberedP2pDevices(devicesFile: Self.me.devicesFile)
            guard !isSending else {
                return end(.done(sentCount == 1 ? L10n.tr("anywhere.sent") : L10n.tr("anywhere.sentMany", sentCount)))
            }
            Task { await saveAll(transfer) }
        case .failed(let code):
            let problem = Self.words(for: code)
            guard !arrivals.isEmpty else { return end(.failed(problem)) }
            Task { await saveAll(transfer, problem: problem) }
        case .incoming: break
        case .cancelled: end(.idle)
        }
    }

    private static func movement(_ event: P2pEvent) -> Movement {
        guard case .transferring(let done, let total, let item, let count, let link) = event else {
            return Movement(done: 0, item: 1, count: 1, isRelayed: false)
        }
        return Movement(done: Double(done) / Double(max(total, 1)), item: Int(item), count: Int(count), isRelayed: link == .relay)
    }

    private static func arrival(_ kind: P2pKind, _ title: String, _ paths: [String]) -> Arrival {
        Arrival(kind: kind, title: title.isEmpty ? "Live Photo" : title, files: paths.map(URL.init(fileURLWithPath:)))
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
        arrivals = []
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
    /// None for the inbox.
    private let run: Int?

    init(_ transfer: AnywhereTransfer, _ run: Int?) {
        self.transfer = transfer
        self.run = run
    }

    func onEvent(event: P2pEvent) {
        // The queue keeps the order; tasks need not.
        DispatchQueue.main.async { [weak transfer, run] in
            MainActor.assumeIsolated {
                if let run { transfer?.handle(event, of: run) } else { transfer?.handleCall(event) }
            }
        }
    }
}
