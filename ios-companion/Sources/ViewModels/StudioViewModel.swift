import Foundation
import SwiftUI
import UIKit

/// Preview presentation mode inside the Studio stage viewport.
enum StudioPreviewMode: String, CaseIterable, Identifiable, Sendable {
    case original
    case lockScreen

    var id: String { rawValue }
}

/// What the card below the stage changes.
enum StudioTool: String, CaseIterable, Identifiable, Sendable {
    case timeline, framing, motion

    var id: String { rawValue }
}

/// A video added to the collage.
struct CollageClip: Equatable {
    let metadata: StudioVideoMetadata
    var still: UIImage?
}

/// Main-actor MVVM state machine for the standalone on-device Video -> Lock Screen Live Photo Studio.
@MainActor
final class StudioViewModel: ObservableObject {
    // MARK: - Published State

    @Published var metadata: StudioVideoMetadata?
    @Published var customTitle: String = ""
    @Published var startSec: Double = 0.0
    @Published var durationSec: Double = 2.5
    @Published var keyframeSec: Double = 1.88
    @Published var previewMode: StudioPreviewMode = .lockScreen
    @Published var losslessPassthrough: Bool = false {
        didSet {
            guard losslessPassthrough != oldValue else { return }
            stopPlayback()
            if edit.playback != .forward { showMainFrame() }
            keepStepSoon()
        }
    }
    /// Leaves the sound out of the Live Photo.
    @Published var removesSound = false
    /// Copies the date, place and camera of the video into the Live Photo.
    @Published var keepsInfo = true
    /// Pictures of the whole video. A place without its own picture yet shows the one before it.
    var filmstrip: [UIImage] { sourceFilmstrip.map(turned) }
    @Published private var sourceFilmstrip: [UIImage] = []
    /// Normalized mono audio peaks across the whole video (0...1), empty when silent.
    @Published private(set) var waveform: [Float] = []
    @Published var tool: StudioTool = .timeline
    /// Small videos start with a motion curve, because the Lock Screen refuses most of them without one.
    @Published private(set) var edit = ClipEdit()
    @Published private(set) var collage: [CollageClip] = []
    @Published private(set) var activePanel = 0
    @Published var autoAdjustBannerVisible: Bool = false

    /// How evenly the chosen clip moves, or nil while it is not measured.
    @Published private(set) var motion: FrameMotion?
    /// A small movie for the chosen direction is being made.
    @Published private(set) var isPreparingPlayback = false
    @Published private(set) var isFindingMoment = false
    /// What the search found, shown beside its button.
    @Published private(set) var momentNote: String?
    var previewImage: UIImage? { sourceImage.map(turned) }
    var rawPreviewImage: UIImage? { sourceImage }
    var isVisuallyEdited: Bool { !losslessPassthrough && (edit.isFramed || edit.isTurned) }
    @Published private var sourceImage: UIImage?
    @Published var isProbing: Bool = false
    @Published var isUpdatingPreview: Bool = false
    @Published var isCreating: Bool = false
    @Published var creationProgress: Double = 0.0
    @Published var creationStatus: String = ""
    @Published var lastResult: StudioCreationResult?
    @Published var errorMessage: String?

    @Published var isPickingFromPhotos: Bool = false
    @Published var isPickingFromFiles: Bool = false
    @Published var isShowingBatch = false

    @Published private(set) var canUndo = false
    @Published private(set) var canRedo = false

    // MARK: - Dependencies & Private Handles

    let player = StudioPlayer()
    let batch: BatchQueue
    private let engine: any VideoStudioProcessing
    private var picksForCollage = false
    private var collageTask: Task<Void, Never>?
    private var previewTask: Task<Void, Never>?
    private var motionTask: Task<Void, Never>?
    private var filmstripTask: Task<Void, Never>?
    private var waveformTask: Task<Void, Never>?
    private var momentTask: Task<Void, Never>?
    /// When the frames of the measured clip are shown, and which of them only repeat the one before.
    private var clipFrames: (start: Double, length: Double, times: [Double], repeated: [Double])?
    private var playbackMovie: (key: String, url: URL)?
    private var renderTask: Task<Void, Never>?
    /// Counts up at every start and stop, so an older preparation knows that it is over.
    private var playId = 0
    private var undoSteps = UndoSteps<Step>()
    private var stepTask: Task<Void, Never>?
    private var isHolding = false
    /// The app's own copies of the added videos. Those of a removed video stay while Undo can bring it back.
    private var collageFiles: Set<URL> = []
    private var workingCopyURL: URL?
    private var isScrubbing = false
    private var isReadingLive = false
    private var wantedLiveSec: Double?

    init(engine: any VideoStudioProcessing = VideoStudioEngine()) {
        self.engine = engine
        batch = BatchQueue(engine: engine)
    }

    // MARK: - Computed Readiness & Slider Bounds

    /// The adjustments that are really used. "Keep original video" leaves the picture and the motion alone.
    var activeEdit: ClipEdit { losslessPassthrough ? ClipEdit() : edit }

    /// The size of the main video as it is shown: a quarter turn swaps its sides.
    var shownSize: PixelSize { activeEdit.turnedSize(width: metadata?.width ?? 9, height: metadata?.height ?? 16) }

    /// Only the way it is drawn changes, so a turn needs no new picture.
    private func turned(_ picture: UIImage) -> UIImage {
        guard activeEdit.isTurned, let image = picture.cgImage else { return picture }
        return UIImage(cgImage: image, scale: picture.scale, orientation: UIImage.Orientation(activeEdit.turn))
    }

    /// The video as it will be after framing and motion, for the Lock Screen checks.
    private var plannedMetadata: StudioVideoMetadata? {
        guard let meta = metadata, activeEdit.isEdited else { return metadata }
        let framed = activeEdit.isFramed
        let condensing = activeEdit.wakeFit == .wake || activeEdit.timeScale(for: durationSec) > 1.005
        return StudioVideoMetadata(
            url: meta.url, fileName: meta.fileName, fileSizeBytes: 0, durationSec: meta.durationSec,
            width: framed ? Int(ClipEdit.canvas.width) : shownSize.width,
            height: framed ? Int(ClipEdit.canvas.height) : shownSize.height,
            fps: condensing ? ClipEdit.wakeFPS : (activeEdit.changesSpeed ? SmoothMotion.frameRate : meta.fps),
            codec: "hevc", isPassthroughCompatible: true, isHDR: false, rotationDegrees: 0, hasAudio: meta.hasAudio
        )
    }

    var readiness: WallpaperReadinessReport? {
        guard let meta = plannedMetadata else { return nil }
        let effDuration = activeEdit.outputDuration(for: durationSec)
        let effKeyframe = startSec + activeEdit.outputCover(for: durationSec, relCover: max(0, keyframeSec - startSec))
        var report = WallpaperReadiness.evaluateUnedited(
            meta: meta,
            startSec: startSec,
            durationSec: effDuration,
            keyframeSec: effKeyframe,
            keepOriginal: losslessPassthrough
        )
        if activeEdit.wakeFit != .off {
            let speed = activeEdit.wakeFit == .wake
                ? max(1.0, max(0, keyframeSec - startSec) / ClipEdit.wakeWindowSec)
                : activeEdit.timeScale(for: durationSec)
            report = report.addingCondense(speed: speed)
        }
        guard let motion else { return report }
        return report.adding(motion, repaired: !losslessPassthrough)
    }

    var autoAdjustPlan: AutoAdjustPlan? {
        guard let meta = plannedMetadata else { return nil }
        return WallpaperReadiness.buildAutoAdjustPlan(
            meta: meta,
            startSec: startSec,
            durationSec: durationSec,
            keyframeSec: keyframeSec,
            keepOriginal: losslessPassthrough
        )
    }

    var totalDurationSec: Double {
        max(0.5, metadata?.durationSec ?? 3.0)
    }

    var minClipDurationSec: Double {
        min(0.5, totalDurationSec)
    }

    var maxClipDurationSec: Double {
        min(edit.wakeFit != .off ? 15.0 : 6.0, totalDurationSec)
    }

    var isDurationIdeal: Bool {
        let eff = activeEdit.outputDuration(for: durationSec)
        return eff >= WallpaperReadiness.idealMinDuration
            && eff <= WallpaperReadiness.idealMaxDuration
    }

    var willReencodeForLockScreen: Bool {
        guard let meta = metadata else { return false }
        if !meta.isPassthroughCompatible { return true }
        if losslessPassthrough { return false }
        if edit.isEdited || motion?.repeated.isEmpty == false || startSec > VideoStudioEngine.latestCopiedStart { return true }
        return WallpaperReadiness.lockScreenSize(width: meta.width, height: meta.height) != nil
            || WallpaperReadiness.lockScreenFPS(meta.fps) != nil
            || WallpaperReadiness.isTooHeavy(meta)
    }

    /// Sound does not fit a picture that runs backwards or is condensed to 1.5 s.
    var canKeepSound: Bool { activeEdit.direction == .forward && activeEdit.wakeFit != .wake && activeEdit.timeScale(for: durationSec) <= 1.005 }

    /// Too small for the Lock Screen unless the motion is smoothed.
    var isSmallVideo: Bool {
        guard let meta = metadata, !activeEdit.isFramed else { return false }
        return SmoothMotion.enlargedSize(width: meta.width, height: meta.height) != nil
    }

    // MARK: - Load Picked Video

    /// A picked video replaces the main one, or joins the collage when it was picked for that.
    func usePickedVideo(from copiedTempURL: URL, displayTitle: String?) async {
        if picksForCollage {
            picksForCollage = false
            await addCollageVideo(from: copiedTempURL)
        } else {
            await loadPickedVideo(from: copiedTempURL, displayTitle: displayTitle)
        }
    }

    func pickMainVideo(fromPhotos: Bool) {
        picksForCollage = false
        if fromPhotos { isPickingFromPhotos = true } else { isPickingFromFiles = true }
    }

    func pickCollageVideo(fromPhotos: Bool) {
        stopPlayback()
        picksForCollage = true
        if fromPhotos { isPickingFromPhotos = true } else { isPickingFromFiles = true }
    }

    func loadPickedVideo(from copiedTempURL: URL, displayTitle: String?) async {
        previewTask?.cancel()
        motionTask?.cancel()
        motion = nil
        clearFilmstrip()
        cancelMomentSearch()
        stopPlayback()
        dropPlaybackMovie()
        player.unload()
        clearCollage()
        edit = ClipEdit()
        errorMessage = nil
        lastResult = nil
        autoAdjustBannerVisible = false
        isProbing = true
        defer { isProbing = false }

        // Clean up any previous private working copy (never touches user's original files).
        if let old = workingCopyURL, old != copiedTempURL {
            try? FileManager.default.removeItem(at: old)
        }
        workingCopyURL = copiedTempURL

        do {
            let probed = try await engine.probeVideo(url: copiedTempURL)
            metadata = probed
            let stem = (displayTitle ?? probed.displayTitle).trimmingCharacters(in: .whitespacesAndNewlines)
            customTitle = stem.isEmpty ? probed.displayTitle : stem

            let clip = StartingClip(total: probed.durationSec)
            startSec = clip.start
            durationSec = clip.length
            keyframeSec = clip.cover
            losslessPassthrough = false
            removesSound = false
            keepsInfo = true
            edit.settle = SmoothMotion.startingStrength(width: probed.width, height: probed.height)
            measureMotion()
            startSteps()

            await extractPreviewNow(at: keyframeSec)
            if metadata?.url == probed.url { loadFilmstrip(of: probed) }
        } catch {
            metadata = nil
            sourceImage = nil
            errorMessage = error.localizedDescription
        }
    }

    func handlePickFailure(_ message: String) {
        errorMessage = message
    }

    func resetWorkspace() {
        previewTask?.cancel()
        motionTask?.cancel()
        motion = nil
        clearFilmstrip()
        cancelMomentSearch()
        stopPlayback()
        dropPlaybackMovie()
        player.unload()
        clearCollage()
        edit = ClipEdit()
        tool = .timeline
        if let old = workingCopyURL {
            try? FileManager.default.removeItem(at: old)
            workingCopyURL = nil
        }
        metadata = nil
        sourceImage = nil
        lastResult = nil
        errorMessage = nil
        autoAdjustBannerVisible = false
    }

    // MARK: - Framing & Collage

    var framing: Framing { edit.panels[activePanel] }

    private var panelSize: CGSize { edit.panelRects[activePanel].size }

    var fitZoom: Double { Framing.fitZoom(source: pictureSize(activePanel), panel: panelSize) }

    var zoomRange: ClosedRange<Double> { (edit.isCollage ? 1 : fitZoom / 2)...Framing.maxZoom }

    /// The picture leaves part of the screen free, so the background is visible.
    var showsBackground: Bool {
        !edit.isCollage && !framing.drawnRect(source: pictureSize(0), panel: ClipEdit.canvas, staysInside: false)
            .insetBy(dx: -0.5, dy: -0.5).contains(CGRect(origin: .zero, size: ClipEdit.canvas))
    }

    /// Upright size of a video, the main one first.
    func pictureSize(_ index: Int) -> CGSize {
        if index == 0 { return shownSize.cgSize }
        let meta = (collage.indices.contains(index - 1) ? collage[index - 1].metadata : nil)
        return CGSize(width: meta?.width ?? 9, height: meta?.height ?? 16)
    }

    func stillImage(_ index: Int) -> UIImage? {
        index == 0 ? previewImage : (collage.indices.contains(index - 1) ? collage[index - 1].still : nil)
    }

    func panelName(_ index: Int) -> String {
        guard edit.isCollage else { return L10n.tr("collage.main") }
        let last = index == edit.panels.count - 1
        if edit.columns { return L10n.tr(index == 0 ? "collage.left" : last ? "collage.right" : "collage.center") }
        return L10n.tr(index == 0 ? "collage.top" : last ? "collage.bottom" : "collage.middle")
    }

    func selectPanel(_ index: Int) {
        guard edit.panels.indices.contains(index), index != activePanel else { return }
        activePanel = index
    }

    func setFraming(_ framing: Framing) {
        guard metadata != nil, !isCreating else { return }
        let next = framing.limited(source: pictureSize(activePanel), panel: panelSize, inCollage: edit.isCollage)
        guard next != edit.panels[activePanel] else { return }
        edit.panels[activePanel] = next
        didEdit()
    }

    func turnRight() {
        guard metadata != nil, !isCreating else { return }
        edit.rotateRight(source: pictureSize(0))
        didEdit()
    }

    func flip() {
        guard metadata != nil, !isCreating else { return }
        edit.flip()
        didEdit()
    }

    func panelDuration(_ index: Int) -> Double {
        if index == 0 { return max(0.1, metadata?.durationSec ?? 2.0) }
        return max(0.1, collage.indices.contains(index - 1) ? collage[index - 1].metadata.durationSec : 2.0)
    }

    func panelCoverSec(_ index: Int) -> Double {
        let dur = panelDuration(index)
        if edit.panels.indices.contains(index), let custom = edit.panels[index].coverSec {
            return min(max(0, custom), dur)
        }
        if index == 0 { return min(max(0, keyframeSec), dur) }
        return max(0, keyframeSec - startSec).truncatingRemainder(dividingBy: dur)
    }

    func setPanelCover(_ sec: Double) {
        guard metadata != nil, !isCreating, edit.isCollage else { return }
        let dur = panelDuration(activePanel)
        let clamped = (min(max(0, sec), dur) * 1000).rounded() / 1000
        var next = edit.panels[activePanel]
        next.coverSec = clamped
        setFraming(next)
        if activePanel == 0 {
            showMainFrame()
        } else {
            refreshCollageStills()
        }
    }

    /// Reset in a collage. The turn belongs to the main video.
    func resetPanel() {
        let hadCustomCover = edit.panels[activePanel].coverSec != nil
        if activePanel == 0 { (edit.quarterTurns, edit.mirrored) = (0, false) }
        edit.panels[activePanel] = Framing()
        didEdit()
        if hadCustomCover {
            if activePanel == 0 { showMainFrame() } else { refreshCollageStills() }
        }
    }

    var canResetPanel: Bool { framing != Framing() || activePanel == 0 && edit.isTurned }

    func setBlurredBackground(_ blurred: Bool) {
        edit.blurredBackground = blurred
        didEdit()
    }

    func setColumns(_ columns: Bool) {
        edit.columns = columns
        fitPanels()
        didEdit()
    }

    /// Another panel shape leaves another amount of room.
    private func fitPanels() {
        for (index, rect) in edit.panelRects.enumerated() {
            edit.panels[index] = edit.panels[index].limited(
                source: pictureSize(index), panel: rect.size, inCollage: edit.isCollage
            )
        }
    }

    func addCollageVideo(from url: URL) async {
        guard metadata != nil, edit.panels.count < 3 else { return }
        errorMessage = nil
        do {
            let probed = try await engine.probeVideo(url: url)
            // The framing of a single video does not carry over: every panel starts filled.
            if !edit.isCollage { edit.panels = [Framing()] }
            collage.append(CollageClip(metadata: probed))
            collageFiles.insert(url)
            edit.panels.append(Framing())
            activePanel = edit.panels.count - 1
            fitPanels()
            didEdit()
            refreshCollageStills()
            if edit.playback != .forward { showMainFrame() }
        } catch {
            try? FileManager.default.removeItem(at: url)
            errorMessage = error.localizedDescription
        }
    }

    func removeCollageVideo(_ index: Int) {
        guard index > 0, collage.indices.contains(index - 1), !isCreating else { return }
        player.unload()
        collage.remove(at: index - 1)
        activePanel = 0
        edit.panels.remove(at: index)
        if !edit.isCollage { edit.panels = [Framing()] }
        fitPanels()
        didEdit()
        if edit.playback != .forward { showMainFrame() }
    }

    /// Removes the app's own copies; the user's videos are never touched.
    private func clearCollage() {
        collageTask?.cancel()
        collage = []
        forgetSteps()
        activePanel = 0
    }

    /// The added videos stand still on the frame the finished picture shows.
    private func refreshCollageStills() {
        collageTask?.cancel()
        guard !collage.isEmpty else { return }
        let offset = max(0, keyframeSec - startSec)
        let panelsSnapshot = edit.panels
        collageTask = Task {
            try? await Task.sleep(nanoseconds: 85_000_000)
            for (clipIdx, clip) in collage.enumerated() {
                guard !Task.isCancelled else { return }
                let url = clip.metadata.url
                let dur = max(0.1, clip.metadata.durationSec)
                let custom = panelsSnapshot.indices.contains(clipIdx + 1) ? panelsSnapshot[clipIdx + 1].coverSec : nil
                let moment = custom.map { min(max(0, $0), dur) } ?? offset.truncatingRemainder(dividingBy: dur)
                let image = try? await engine.extractFramePreview(url: url, timeSec: moment, maxSize: 1080)
                guard !Task.isCancelled, let image, let index = collage.firstIndex(where: { $0.metadata.url == url }) else { continue }
                collage[index].still = image
            }
        }
    }

    private func didEdit() {
        stopPlayback()
        lastResult = nil
        if previewMode != .lockScreen { previewMode = .lockScreen }
        keepStepSoon()
    }

    // MARK: - Undo and Redo

    private struct Step: Equatable {
        let startSec, durationSec, keyframeSec: Double
        let losslessPassthrough: Bool
        let edit: ClipEdit
        /// Without the still pictures, which change with the main frame.
        let collage: [StudioVideoMetadata]
    }

    private var currentStep: Step {
        Step(startSec: startSec, durationSec: durationSec, keyframeSec: keyframeSec,
             losslessPassthrough: losslessPassthrough, edit: edit, collage: collage.map(\.metadata))
    }

    private func startSteps() {
        stepTask?.cancel()
        undoSteps.reset(currentStep)
        showSteps()
    }

    private func forgetSteps() {
        stepTask?.cancel()
        undoSteps.clear()
        showSteps()
    }

    /// Several quick changes are one step.
    private func keepStepSoon() {
        stepTask?.cancel()
        guard !isHolding else { return }
        stepTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 450_000_000)
            guard !Task.isCancelled else { return }
            self?.keepStep()
        }
    }

    private func keepStep() {
        stepTask?.cancel()
        guard metadata != nil, !undoSteps.steps.isEmpty, !isHolding else { return }
        undoSteps.add(currentStep)
        showSteps()
    }

    /// A whole drag is one step, however long the finger rests.
    func setHolding(_ held: Bool) {
        guard held != isHolding else { return }
        isHolding = held
        if !held { keepStep() }
    }

    func undo() { goToStep { $0.undo() } }
    func redo() { goToStep { $0.redo() } }

    private func goToStep(_ move: (inout UndoSteps<Step>) -> Step?) {
        guard metadata != nil, !isCreating, !isProbing, !isHolding else { return }
        keepStep() // a change that is still waiting
        guard let step = move(&undoSteps) else { return }
        stopPlayback()
        cancelMomentSearch()
        if step.collage != collage.map(\.metadata) {
            player.unload()
            let stills = Dictionary(collage.map { ($0.metadata.url, $0.still) }, uniquingKeysWith: { first, _ in first })
            collage = step.collage.map { CollageClip(metadata: $0, still: stills[$0.url] ?? nil) }
        }
        let isOtherClip = step.startSec != startSec || step.durationSec != durationSec
        activePanel = min(activePanel, step.edit.panels.count - 1)
        edit = step.edit
        (startSec, durationSec, keyframeSec) = (step.startSec, step.durationSec, step.keyframeSec)
        losslessPassthrough = step.losslessPassthrough
        stepTask?.cancel()
        if isOtherClip { measureMotion() }
        if activeEdit.isEdited, previewMode != .lockScreen { previewMode = .lockScreen }
        autoAdjustBannerVisible = false
        lastResult = nil
        showMainFrame()
        showSteps()
    }

    private func showSteps() {
        if canUndo != undoSteps.canUndo { canUndo = undoSteps.canUndo }
        if canRedo != undoSteps.canRedo { canRedo = undoSteps.canRedo }
        // A video that no step needs any more. Only the app's own copy is deleted.
        let needed = Set(undoSteps.steps.flatMap(\.collage).map(\.url) + collage.map(\.metadata.url))
        for url in collageFiles.subtracting(needed) { try? FileManager.default.removeItem(at: url) }
        collageFiles.formIntersection(needed)
    }

    // MARK: - Motion

    var settleCurve: SettleCurve {
        let edit = activeEdit
        return SettleCurve(
            duration: durationSec, cover: max(0, min(keyframeSec - startSec, durationSec)),
            strength: edit.settle, curve: edit.curve
        )
    }

    /// nil is the original speed.
    func chooseCurve(_ curve: MotionCurve?) {
        if let curve {
            edit.curve = curve
            if !edit.changesSpeed { edit.settle = 0.5 }
        } else {
            edit.settle = 0
        }
        didEdit()
        playPreview()
    }

    func setSettle(_ strength: Double) {
        guard abs(strength - edit.settle) > 0.001 else { return }
        edit.settle = min(ClipEdit.maxSettle, max(0, strength))
        didEdit()
    }

    func replayMotion() {
        if previewMode != .lockScreen { previewMode = .lockScreen }
        playPreview()
    }

    func setPlayback(_ playback: Playback) {
        guard playback != edit.playback else { return }
        edit.playback = playback
        didEdit()
        showMainFrame()
        playPreview()
    }

    func setWakeFit(_ mode: WakeFit) {
        guard mode != edit.wakeFit else { return }
        edit.wakeFit = mode
        didEdit()
        replayMotion()
    }

    func setWakeTarget(_ seconds: Double) {
        let clamped = min(ClipEdit.wakeMaxTargetSec, max(ClipEdit.wakeDurationSec, (seconds * 10).rounded() / 10))
        guard abs(clamped - edit.wakeTargetSec) > 0.001 else { return }
        edit.wakeTargetSec = clamped
        didEdit()
    }

    func playPreview() {
        guard let meta = metadata, !isCreating else { return }
        stopPlayback()
        let others = previewMode == .lockScreen && activeEdit.isCollage ? collage.map(\.metadata.url) : []
        guard activeEdit.direction != .forward || activeEdit.isTurned else {
            play([meta.url] + others, from: startSec)
            return
        }
        let id = playId
        isPreparingPlayback = true
        Task {
            let movie = await moviePlaying(activeEdit, of: meta, for: id)
            guard id == playId else { return }
            isPreparingPlayback = false
            if let movie { play([movie] + others, from: 0) }
        }
    }

    private func play(_ urls: [URL], from start: Double) {
        let scale = activeEdit.timeScale(for: durationSec)
        let isWakePack = activeEdit.wakeFit == .wake
        let writtenFps = (isWakePack || scale > 1.005) ? ClipEdit.wakeFPS : (activeEdit.changesSpeed ? SmoothMotion.frameRate : max(1.0, metadata?.fps ?? 30.0))
        let cover = max(0, min(keyframeSec - startSec, durationSec))
        let lockWindow = isWakePack ? max(0.05, cover) : min((14.0 / writtenFps) * scale, max(0.05, cover))
        let wakeStart = max(0, cover - lockWindow)
        player.play(StudioPlayer.Scene(
            urls: urls, startSec: start, curve: settleCurve,
            timeScale: scale, wakeStartSec: wakeStart, lockWindowSec: lockWindow,
            wakes: previewMode == .lockScreen
        ))
    }

    func stopPlayback() {
        playId += 1
        if isPreparingPlayback { isPreparingPlayback = false }
        player.stop()
    }

    /// A player shows a file as it is, so another direction or a turned video needs a small movie. The last one is kept.
    private func moviePlaying(_ edit: ClipEdit, of meta: StudioVideoMetadata, for id: Int) async -> URL? {
        let (start, length) = (startSec, durationSec)
        let key = "\(meta.url.path)|\(start)|\(length)|\(edit.direction.rawValue)|\(edit.turn.rawValue)"
        if let playbackMovie, playbackMovie.key == key { return playbackMovie.url }
        await renderTask?.value // never two at once
        guard id == playId else { return nil }
        let task = Task {
            dropPlaybackMovie()
            do {
                let url = try await engine.renderPlayback(of: meta.url, startSec: start, durationSec: length, edit: edit)
                playbackMovie = (key, url)
                if metadata?.url != meta.url { dropPlaybackMovie() }
            } catch {
                if id == playId { errorMessage = error.localizedDescription }
            }
        }
        renderTask = task
        await task.value
        return playbackMovie?.key == key ? playbackMovie?.url : nil
    }

    private func dropPlaybackMovie() {
        if let playbackMovie { try? FileManager.default.removeItem(at: playbackMovie.url.deletingLastPathComponent()) }
        playbackMovie = nil
    }

    func togglePlayback() {
        if player.isPlaying || isPreparingPlayback { stopPlayback() } else { playPreview() }
    }

    func toggleLoop() {
        player.loops.toggle()
        if player.loops, !player.isPlaying, !isPreparingPlayback { playPreview() }
    }

    // MARK: - Timeline Sliders & Debounced Preview

    /// The main frame stays where it is as long as the clip still contains it, and moves with the whole clip.
    func updateRange(_ span: ClipTrim.Span, moving part: ClipTrim.Part) {
        guard let meta = metadata else { return }
        cancelMomentSearch()
        let moved = span.start - startSec
        // Sums of frame times are off by a hair, which would turn 1.5 s into "shorter than 1.5 s".
        let length = (span.length * 1_000_000).rounded() / 1_000_000
        startSec = span.start
        durationSec = length
        measureMotion()
        keyframeSec = max(span.start, min(part == .window ? keyframeSec + moved : keyframeSec, span.start + length))
        lastResult = nil
        keepStepSoon()
        // A finger on a handle wants to see where the clip starts or ends.
        switch part {
        case .start where isScrubbing: schedulePreviewExtraction(at: span.start)
        case .end where isScrubbing: schedulePreviewExtraction(at: max(span.start, span.end - 1.5 / max(1, meta.fps)))
        default: showMainFrame()
        }
    }

    /// While a finger is down the preview follows it; afterwards it shows the main frame again.
    func setScrubbing(_ active: Bool) {
        guard active != isScrubbing else { return }
        isScrubbing = active
        if !active {
            wantedLiveSec = nil
            showMainFrame()
        }
    }

    func updateKeyframe(_ newKeyframe: Double) {
        cancelMomentSearch()
        let clamped = max(startSec, min(newKeyframe, startSec + durationSec))
        keyframeSec = clamped
        lastResult = nil
        keepStepSoon()
        showMainFrame()
    }

    /// Updates both clip duration (Y-axis) and cover frame offset (X-axis) atomically from the 2D XY Pad.
    func updateDurationAndKeyframe(duration newDuration: Double, keyframeOffset newOffset: Double) {
        guard let meta = metadata else { return }
        cancelMomentSearch()
        let clampedDur = max(minClipDurationSec, min(newDuration, maxClipDurationSec))
        durationSec = clampedDur
        if startSec + durationSec > meta.durationSec {
            startSec = max(0.0, meta.durationSec - durationSec)
        }
        let clampedOffset = max(0.0, min(newOffset, durationSec))
        keyframeSec = startSec + clampedOffset
        measureMotion()
        lastResult = nil
        keepStepSoon()
        showMainFrame()
    }

    /// Reads the chosen clip once the finger rests. The last result stays until then, so nothing flickers.
    private func measureMotion() {
        motionTask?.cancel()
        guard let url = metadata?.url else { return }
        let (start, length) = (startSec, durationSec)
        motionTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 350_000_000)
            guard !Task.isCancelled else { return }
            let reading = try? await MotionMeter.measure(url: url, startSec: start, durationSec: length)
            guard !Task.isCancelled, let self, self.metadata?.url == url else { return }
            self.motion = reading?.motion
            self.clipFrames = reading.map { (start, length, $0.times, $0.repeatedTimes) }
            if self.activeEdit.direction != .forward, !self.isScrubbing { self.refreshMainFrame() }
        }
    }

    // MARK: - Filmstrip

    private func clearFilmstrip() {
        filmstripTask?.cancel()
        waveformTask?.cancel()
        sourceFilmstrip = []
        waveform = []
    }

    /// Starts after the first preview, so the page never waits for it.
    private func loadFilmstrip(of meta: StudioVideoMetadata) {
        clearFilmstrip()
        filmstripTask = Task(priority: .utility) { [weak self] in
            await Filmstrip.read(meta.url, durationSec: meta.durationSec) { index, picture in
                guard !Task.isCancelled, let self else { return }
                let earlier = self.sourceFilmstrip.isEmpty ? Array(repeating: picture, count: Filmstrip.count) : self.sourceFilmstrip
                self.sourceFilmstrip = earlier.enumerated().map { $0.offset < index ? $0.element : picture }
            }
        }
        if meta.hasAudio {
            waveformTask = Task(priority: .utility) { [weak self] in
                let peaks = await AudioWaveform.read(meta.url, durationSec: meta.durationSec)
                guard !Task.isCancelled, let self, self.metadata?.url == meta.url else { return }
                self.waveform = peaks
            }
        }
    }

    func stepMainFrame(by frames: Int) {
        guard let meta = metadata else { return }
        let step = Double(frames) / max(1, meta.fps)
        let next = min(max(keyframeSec + step, startSec), startSec + durationSec)
        updateKeyframe(next)
    }

    // MARK: - Live Preview

    /// The moment of the video that is on screen at the main frame. It differs when the clip does not play forward
    /// or when panel 0 has a custom resting frame in a collage.
    private var coverSourceSec: Double {
        if activeEdit.isCollage, let custom = activeEdit.panels.first?.coverSec {
            return min(max(0, custom), panelDuration(0))
        }
        let direction = activeEdit.direction
        guard direction != .forward, let meta = metadata else { return keyframeSec }
        let isMeasured = clipFrames.map { $0.start == startSec && $0.length == durationSec } ?? false
        // Until the clip is measured, its frames are taken to be evenly spaced.
        let times = isMeasured ? clipFrames!.times : Array(stride(from: 0, to: durationSec, by: 1 / max(1, meta.fps)))
        let order = FrameOrder(
            frames: times, repeated: isMeasured ? clipFrames!.repeated : [], length: durationSec,
            wantedCover: max(0, keyframeSec - startSec), playback: direction
        )
        // A little after the start of the frame, so rounding cannot pick the one before it.
        return startSec + (order?.sourceCover ?? 0) + 0.002
    }

    private func showMainFrame() { schedulePreviewExtraction(at: coverSourceSec) }

    /// Like `showMainFrame`, but a running preview goes on.
    private func refreshMainFrame() {
        previewTask?.cancel()
        previewTask = Task { await extractPreviewNow(at: coverSourceSec) }
    }

    private func schedulePreviewExtraction(at timeSec: Double) {
        previewTask?.cancel()
        stopPlayback()
        if !isScrubbing { refreshCollageStills() }
        if isScrubbing {
            showLive(timeSec)
            return
        }
        previewTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 85_000_000)
            guard !Task.isCancelled, let self else { return }
            await self.extractPreviewNow(at: timeSec)
        }
    }

    /// Reads one small frame at a time and always continues with the newest position, so the picture keeps moving.
    private func showLive(_ timeSec: Double) {
        wantedLiveSec = timeSec
        guard !isReadingLive, let url = metadata?.url else { return }
        isReadingLive = true
        Task {
            while let next = wantedLiveSec, metadata?.url == url {
                wantedLiveSec = nil
                let image = try? await engine.extractFramePreview(url: url, timeSec: next, maxSize: 640)
                if let image, isScrubbing, metadata?.url == url { sourceImage = image }
            }
            isReadingLive = false
        }
    }

    private func extractPreviewNow(at timeSec: Double) async {
        guard let url = metadata?.url else { return }
        isUpdatingPreview = true
        defer { isUpdatingPreview = false }
        if let img = try? await engine.extractFramePreview(url: url, timeSec: timeSec, maxSize: 1080) {
            if !Task.isCancelled {
                sourceImage = img
            }
        }
    }

    // MARK: - Best Moment

    var canFindMoment: Bool { (metadata?.durationSec ?? 0) > BestMoment.shortestVideo }

    /// Suggests a clip of a longer video. Moving the timeline meanwhile ends the search: nothing may jump under a finger.
    func findBestMoment() {
        guard let meta = metadata, canFindMoment, !isCreating else { return }
        cancelMomentSearch()
        isFindingMoment = true
        momentTask = Task { [weak self] in
            do {
                let found = try await MomentScanner.bestMoment(in: meta)
                guard !Task.isCancelled, let self else { return }
                self.isFindingMoment = false
                if let found { self.use(found) } else { self.momentNote = L10n.tr("studio.moment.none") }
            } catch {
                guard !Task.isCancelled, let self else { return }
                self.isFindingMoment = false
                self.errorMessage = error.localizedDescription
            }
        }
    }

    private func use(_ moment: BestMoment) {
        startSec = moment.start
        durationSec = moment.length
        keyframeSec = moment.cover
        momentNote = L10n.tr("studio.moment.found", moment.start)
        measureMotion()
        lastResult = nil
        keepStepSoon()
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        showMainFrame()
    }

    private func cancelMomentSearch() {
        momentTask?.cancel()
        if isFindingMoment { isFindingMoment = false }
        if momentNote != nil { momentNote = nil }
    }

    // MARK: - Several Videos

    /// Nothing else works on a video while the list is open.
    func openBatch() {
        guard !isCreating else { return }
        stopPlayback()
        cancelMomentSearch()
        isShowingBatch = true
    }

    // MARK: - One-Tap Auto-Adjust

    func applyAutoAdjust() {
        guard let plan = autoAdjustPlan else { return }
        cancelMomentSearch()
        startSec = plan.targetStartSec
        durationSec = plan.targetDurationSec
        keyframeSec = plan.targetKeyframeSec
        losslessPassthrough = false
        measureMotion()
        autoAdjustBannerVisible = true
        lastResult = nil
        keepStepSoon()

        let generator = UINotificationFeedbackGenerator()
        generator.notificationOccurred(.success)
        showMainFrame()
    }

    // MARK: - Create & Save Live Photo

    func createAndSave(recentStore: RecentStore) async {
        guard let meta = metadata, !isCreating else { return }
        stopPlayback()
        cancelMomentSearch()
        isCreating = true
        errorMessage = nil
        lastResult = nil
        creationProgress = 0.05
        creationStatus = L10n.tr("studio.create.preparing")
        UIApplication.shared.isIdleTimerDisabled = true
        defer {
            isCreating = false
            UIApplication.shared.isIdleTimerDisabled = false
        }

        let resize = losslessPassthrough ? nil : WallpaperReadiness.lockScreenSize(width: shownSize.width, height: shownSize.height)
        let targetFPS = losslessPassthrough ? nil : WallpaperReadiness.lockScreenFPS(meta.fps)
        let destinationDir = recentStore.mediaDirectoryURL
        await renderTask?.value // two at once would only need more memory

        do {
            let result = try await engine.createLivePhoto(
                from: meta.url,
                title: customTitle.isEmpty ? meta.displayTitle : customTitle,
                startSec: startSec,
                durationSec: durationSec,
                keyframeSec: keyframeSec,
                losslessPassthrough: losslessPassthrough,
                edit: edit,
                collageVideos: collage.map(\.metadata.url),
                autoAdjustSize: resize,
                targetFPS: targetFPS,
                muted: removesSound,
                info: meta.source.kept(keepsInfo),
                savesToPhotos: true,
                destinationDir: destinationDir,
                onProgress: { [weak self] progress, statusText in
                    Task { @MainActor [weak self] in
                        self?.creationProgress = progress
                        self?.creationStatus = statusText
                    }
                }
            )
            lastResult = result
            recentStore.recordStudioCreation(result)
            let generator = UINotificationFeedbackGenerator()
            generator.notificationOccurred(.success)
        } catch {
            errorMessage = error.localizedDescription
            let generator = UINotificationFeedbackGenerator()
            generator.notificationOccurred(.error)
        }
    }

    func openPhotosApp() {
        if let url = URL(string: "photos-redirect://") {
            UIApplication.shared.open(url)
        }
    }
}

private extension UIImage.Orientation {
    /// Both have the same names, but other numbers.
    init(_ orientation: CGImagePropertyOrientation) {
        switch orientation {
        case .up: self = .up
        case .upMirrored: self = .upMirrored
        case .down: self = .down
        case .downMirrored: self = .downMirrored
        case .left: self = .left
        case .leftMirrored: self = .leftMirrored
        case .right: self = .right
        case .rightMirrored: self = .rightMirrored
        }
    }
}
