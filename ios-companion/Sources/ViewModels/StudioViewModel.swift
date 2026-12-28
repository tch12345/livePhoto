import Foundation
import SwiftUI
import UIKit

/// Preview presentation mode inside the Studio stage viewport.
enum StudioPreviewMode: String, CaseIterable, Identifiable, Sendable {
    case original
    case lockScreen

    var id: String { rawValue }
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
    @Published var losslessPassthrough: Bool = false
    /// Slows into the cover frame. On by itself for small videos, which the Lock Screen otherwise refuses.
    @Published var smoothMotion: Bool = false
    @Published var autoAdjustBannerVisible: Bool = false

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

    private let engine: any VideoStudioProcessing
    private var previewTask: Task<Void, Never>?
    private var workingCopyURL: URL?
    private var isScrubbing = false
    private var isReadingLive = false
    private var wantedLiveSec: Double?

    init(engine: any VideoStudioProcessing = VideoStudioEngine()) {
        self.engine = engine
    }

    // MARK: - Computed Readiness & Slider Bounds

    var readiness: WallpaperReadinessReport? {
        guard let meta = metadata else { return nil }
        return WallpaperReadiness.evaluateUnedited(
            meta: meta,
            startSec: startSec,
            durationSec: durationSec,
            keyframeSec: keyframeSec,
            keepOriginal: losslessPassthrough
        )
    }

    var autoAdjustPlan: AutoAdjustPlan? {
        guard let meta = metadata else { return nil }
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
        if smoothMotion { return true }
        return WallpaperReadiness.lockScreenSize(width: meta.width, height: meta.height) != nil
            || WallpaperReadiness.lockScreenFPS(meta.fps) != nil
    }

    /// Too small for the Lock Screen unless the motion is smoothed.
    var isSmallVideo: Bool {
        guard let meta = metadata else { return false }
        return SmoothMotion.enlargedSize(width: meta.width, height: meta.height) != nil
    }

    // MARK: - Load Picked Video

    func loadPickedVideo(from copiedTempURL: URL, displayTitle: String?) async {
        previewTask?.cancel()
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
            smoothMotion = isSmallVideo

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

    // MARK: - Timeline Sliders & Debounced Preview

    /// The main frame stays where it is as long as the clip still contains it, and moves with the whole clip.
    func updateRange(_ span: ClipTrim.Span, moving part: ClipTrim.Part) {
        guard let meta = metadata else { return }
        let moved = span.start - startSec
        // Sums of frame times are off by a hair, which would turn 1.5 s into "shorter than 1.5 s".
        let length = (span.length * 1_000_000).rounded() / 1_000_000
        startSec = span.start
        durationSec = length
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
        lastResult = nil
        schedulePreviewExtraction(at: keyframeSec)
    }

    private func schedulePreviewExtraction(at timeSec: Double) {
        previewTask?.cancel()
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
        autoAdjustBannerVisible = true
        lastResult = nil

        let generator = UINotificationFeedbackGenerator()
        generator.notificationOccurred(.success)
        schedulePreviewExtraction(at: keyframeSec)
    }

    // MARK: - Create & Save Live Photo

    func createAndSave(recentStore: RecentStore) async {
        guard let meta = metadata, !isCreating else { return }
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
                smoothMotion: smoothMotion,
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
