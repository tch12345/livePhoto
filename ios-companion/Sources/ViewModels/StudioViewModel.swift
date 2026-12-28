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
        didSet { if losslessPassthrough != oldValue { player.stop() } }
    }
    @Published var tool: StudioTool = .timeline
    /// Small videos start with a motion curve, because the Lock Screen refuses most of them without one.
    @Published private(set) var edit = ClipEdit()
    @Published private(set) var collage: [CollageClip] = []
    @Published private(set) var activePanel = 0
    @Published var autoAdjustBannerVisible: Bool = false

    /// How evenly the chosen clip moves, or nil while it is not measured.
    @Published private(set) var motion: FrameMotion?
    @Published var previewImage: UIImage?
    @Published var isProbing: Bool = false
    @Published var isUpdatingPreview: Bool = false
    @Published var isCreating: Bool = false
    @Published var creationProgress: Double = 0.0
    @Published var creationStatus: String = ""
    @Published var lastResult: StudioCreationResult?
    @Published var errorMessage: String?

    @Published var isPickingFromPhotos: Bool = false
    @Published var isPickingFromFiles: Bool = false

    // MARK: - Dependencies & Private Handles

    let player = StudioPlayer()
    private let engine: any VideoStudioProcessing
    private var picksForCollage = false
    private var collageTask: Task<Void, Never>?
    private var previewTask: Task<Void, Never>?
    private var motionTask: Task<Void, Never>?
    private var workingCopyURL: URL?
    private var isScrubbing = false
    private var isReadingLive = false
    private var wantedLiveSec: Double?

    init(engine: any VideoStudioProcessing = VideoStudioEngine()) {
        self.engine = engine
    }

    // MARK: - Computed Readiness & Slider Bounds

    /// The adjustments that are really used. "Keep original video" leaves the picture and the motion alone.
    var activeEdit: ClipEdit { losslessPassthrough ? ClipEdit() : edit }

    /// The video as it will be after framing and motion, for the Lock Screen checks.
    private var plannedMetadata: StudioVideoMetadata? {
        guard let meta = metadata, activeEdit.isEdited else { return metadata }
        let framed = activeEdit.isFramed
        return StudioVideoMetadata(
            url: meta.url, fileName: meta.fileName, fileSizeBytes: meta.fileSizeBytes, durationSec: meta.durationSec,
            width: framed ? Int(ClipEdit.canvas.width) : meta.width,
            height: framed ? Int(ClipEdit.canvas.height) : meta.height,
            fps: activeEdit.changesSpeed ? SmoothMotion.frameRate : meta.fps,
            codec: "hevc", isPassthroughCompatible: true, isHDR: false, rotationDegrees: 0, hasAudio: meta.hasAudio
        )
    }

    var readiness: WallpaperReadinessReport? {
        guard let meta = plannedMetadata else { return nil }
        let report = WallpaperReadiness.evaluateUnedited(
            meta: meta,
            startSec: startSec,
            durationSec: durationSec,
            keyframeSec: keyframeSec,
            keepOriginal: losslessPassthrough
        )
        guard let motion else { return report }
        return report.adding(motion, repaired: !losslessPassthrough && !activeEdit.isCollage)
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
        min(6.0, totalDurationSec)
    }

    var isDurationIdeal: Bool {
        durationSec >= WallpaperReadiness.idealMinDuration
            && durationSec <= WallpaperReadiness.idealMaxDuration
    }

    var willReencodeForLockScreen: Bool {
        guard let meta = metadata else { return false }
        if !meta.isPassthroughCompatible { return true }
        if losslessPassthrough { return false }
        if edit.isEdited || motion?.repeated.isEmpty == false || startSec > VideoStudioEngine.latestCopiedStart { return true }
        return WallpaperReadiness.lockScreenSize(width: meta.width, height: meta.height) != nil
            || WallpaperReadiness.lockScreenFPS(meta.fps) != nil
    }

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
        player.stop()
        picksForCollage = true
        if fromPhotos { isPickingFromPhotos = true } else { isPickingFromFiles = true }
    }

    func loadPickedVideo(from copiedTempURL: URL, displayTitle: String?) async {
        previewTask?.cancel()
        motionTask?.cancel()
        motion = nil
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

            let initialDur: Double
            if probed.durationSec >= 2.5 {
                initialDur = 2.5
            } else if probed.durationSec >= 1.5 {
                initialDur = probed.durationSec
            } else {
                initialDur = max(0.5, probed.durationSec)
            }
            startSec = 0.0
            durationSec = min(initialDur, probed.durationSec)
            keyframeSec = min(probed.durationSec, startSec + durationSec * 0.75)
            losslessPassthrough = false
            edit.settle = isSmallVideo ? SmoothMotion.strength : 0
            measureMotion()

            await extractPreviewNow(at: keyframeSec)
        } catch {
            metadata = nil
            previewImage = nil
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
        player.unload()
        clearCollage()
        edit = ClipEdit()
        tool = .timeline
        if let old = workingCopyURL {
            try? FileManager.default.removeItem(at: old)
            workingCopyURL = nil
        }
        metadata = nil
        previewImage = nil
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
        let meta = index == 0 ? metadata : (collage.indices.contains(index - 1) ? collage[index - 1].metadata : nil)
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
            edit.panels.append(Framing())
            activePanel = edit.panels.count - 1
            fitPanels()
            didEdit()
            refreshCollageStills()
        } catch {
            try? FileManager.default.removeItem(at: url)
            errorMessage = error.localizedDescription
        }
    }

    func removeCollageVideo(_ index: Int) {
        guard index > 0, collage.indices.contains(index - 1), !isCreating else { return }
        player.unload()
        let removed = collage.remove(at: index - 1)
        activePanel = 0
        edit.panels.remove(at: index)
        if !edit.isCollage { edit.panels = [Framing()] }
        fitPanels()
        didEdit()
        try? FileManager.default.removeItem(at: removed.metadata.url)
    }

    /// Removes the app's own copies; the user's videos are never touched.
    private func clearCollage() {
        collageTask?.cancel()
        collage.forEach { try? FileManager.default.removeItem(at: $0.metadata.url) }
        collage = []
        activePanel = 0
    }

    /// The added videos stand still on the frame the finished picture shows.
    private func refreshCollageStills() {
        collageTask?.cancel()
        guard !collage.isEmpty else { return }
        let offset = max(0, keyframeSec - startSec)
        collageTask = Task {
            try? await Task.sleep(nanoseconds: 85_000_000)
            for clip in collage {
                guard !Task.isCancelled else { return }
                let url = clip.metadata.url
                let moment = offset.truncatingRemainder(dividingBy: max(0.1, clip.metadata.durationSec))
                let image = try? await engine.extractFramePreview(url: url, timeSec: moment, maxSize: 1080)
                guard !Task.isCancelled, let image, let index = collage.firstIndex(where: { $0.metadata.url == url }) else { continue }
                collage[index].still = image
            }
        }
    }

    private func didEdit() {
        player.stop()
        lastResult = nil
        if previewMode != .lockScreen { previewMode = .lockScreen }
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

    func playPreview() {
        guard let meta = metadata, !isCreating else { return }
        let inCollage = previewMode == .lockScreen && activeEdit.isCollage
        player.play(StudioPlayer.Scene(
            urls: [meta.url] + (inCollage ? collage.map(\.metadata.url) : []),
            startSec: startSec, curve: settleCurve, wakes: previewMode == .lockScreen
        ))
    }

    func togglePlayback() {
        if player.isPlaying { player.stop() } else { playPreview() }
    }

    func toggleLoop() {
        player.loops.toggle()
        if player.loops, !player.isPlaying { playPreview() }
    }

    // MARK: - Timeline Sliders & Debounced Preview

    /// The main frame stays where it is as long as the clip still contains it, and moves with the whole clip.
    func updateRange(_ span: ClipTrim.Span, moving part: ClipTrim.Part) {
        guard let meta = metadata else { return }
        let moved = span.start - startSec
        // Sums of frame times are off by a hair, which would turn 1.5 s into "shorter than 1.5 s".
        let length = (span.length * 1_000_000).rounded() / 1_000_000
        startSec = span.start
        durationSec = length
        measureMotion()
        keyframeSec = max(span.start, min(part == .window ? keyframeSec + moved : keyframeSec, span.start + length))
        lastResult = nil
        // A finger on a handle wants to see where the clip starts or ends.
        switch part {
        case .start where isScrubbing: schedulePreviewExtraction(at: span.start)
        case .end where isScrubbing: schedulePreviewExtraction(at: max(span.start, span.end - 1.5 / max(1, meta.fps)))
        default: schedulePreviewExtraction(at: keyframeSec)
        }
    }

    /// While a finger is down the preview follows it; afterwards it shows the main frame again.
    func setScrubbing(_ active: Bool) {
        guard active != isScrubbing else { return }
        isScrubbing = active
        if !active {
            wantedLiveSec = nil
            schedulePreviewExtraction(at: keyframeSec)
        }
    }

    func updateKeyframe(_ newKeyframe: Double) {
        let clamped = max(startSec, min(newKeyframe, startSec + durationSec))
        keyframeSec = clamped
        lastResult = nil
        schedulePreviewExtraction(at: clamped)
    }

    /// Updates both clip duration (Y-axis) and cover frame offset (X-axis) atomically from the 2D XY Pad.
    func updateDurationAndKeyframe(duration newDuration: Double, keyframeOffset newOffset: Double) {
        guard let meta = metadata else { return }
        let clampedDur = max(minClipDurationSec, min(newDuration, maxClipDurationSec))
        durationSec = clampedDur
        if startSec + durationSec > meta.durationSec {
            startSec = max(0.0, meta.durationSec - durationSec)
        }
        let clampedOffset = max(0.0, min(newOffset, durationSec))
        keyframeSec = startSec + clampedOffset
        measureMotion()
        lastResult = nil
        schedulePreviewExtraction(at: keyframeSec)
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
        }
    }

    private func schedulePreviewExtraction(at timeSec: Double) {
        previewTask?.cancel()
        player.stop()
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
                if let image, isScrubbing, metadata?.url == url { previewImage = image }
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
                previewImage = img
            }
        }
    }

    // MARK: - One-Tap Auto-Adjust

    func applyAutoAdjust() {
        guard let plan = autoAdjustPlan else { return }
        startSec = plan.targetStartSec
        durationSec = plan.targetDurationSec
        keyframeSec = plan.targetKeyframeSec
        losslessPassthrough = false
        measureMotion()
        autoAdjustBannerVisible = true
        lastResult = nil

        let generator = UINotificationFeedbackGenerator()
        generator.notificationOccurred(.success)
        schedulePreviewExtraction(at: keyframeSec)
    }

    // MARK: - Create & Save Live Photo

    func createAndSave(recentStore: RecentStore) async {
        guard let meta = metadata, !isCreating else { return }
        player.stop()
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

        let resize = losslessPassthrough ? nil : WallpaperReadiness.lockScreenSize(width: meta.width, height: meta.height)
        let targetFPS = losslessPassthrough ? nil : WallpaperReadiness.lockScreenFPS(meta.fps)
        let destinationDir = recentStore.mediaDirectoryURL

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
