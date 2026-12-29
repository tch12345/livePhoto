import CoreGraphics
import Foundation

// MARK: - Studio Video Metadata & Size Types

/// Even-dimension pixel size used for Lock Screen video scaling calculations.
struct PixelSize: Equatable, Hashable, Codable, Sendable {
    let width: Int
    let height: Int

    var cgSize: CGSize {
        CGSize(width: CGFloat(width), height: CGFloat(height))
    }

    var formatted: String {
        "\(width)×\(height)"
    }
}

/// Probed properties of a user-selected video ready for on-device Live Photo creation.
struct StudioVideoMetadata: Equatable, Sendable {
    let url: URL
    let fileName: String
    let fileSizeBytes: Int64
    let durationSec: Double
    let width: Int
    let height: Int
    let fps: Double
    let codec: String
    let isPassthroughCompatible: Bool
    let isHDR: Bool
    let rotationDegrees: Int
    let hasAudio: Bool
    var source = SourceInfo()

    var displayTitle: String {
        let stem = (fileName as NSString).deletingPathExtension
        return stem.isEmpty ? "LivePhoto" : stem
    }

    var aspectRatio: CGFloat {
        guard width > 0, height > 0 else { return 9.0 / 16.0 }
        return CGFloat(width) / CGFloat(height)
    }

    var isPortrait: Bool {
        height >= width
    }
}

// MARK: - Readiness Check Models

/// Outcome of a single Lock Screen Live Wallpaper rule check.
enum WallpaperCheckStatus: String, Codable, Equatable, Sendable {
    case pass
    case warn
    case fail
}

/// Overall pass verdict displayed prominently in Studio and Recent history.
enum WallpaperPassVerdict: String, Codable, Equatable, Sendable {
    case pass
    case risk
    case fail

    var label: String {
        switch self {
        case .pass: return L10n.tr("verdict.pass")
        case .risk: return L10n.tr("verdict.risk")
        case .fail: return L10n.tr("verdict.fail")
        }
    }

    var symbolName: String {
        switch self {
        case .pass: return "checkmark.circle.fill"
        case .risk: return "exclamationmark.triangle.fill"
        case .fail: return "xmark.octagon.fill"
        }
    }
}

/// Identifier of each Lock Screen compatibility rule (mirrors `crates/livephoto-core/src/wallpaper.rs`).
enum WallpaperCheckID: String, Codable, Equatable, Sendable {
    case duration
    case codec
    case resize
    case autofix
    case lighter
    case fps
    case keyframe
    case leadin
    case aspect
    case size
    case bitrate
    case condense
    case motion
    case metadata
}

/// Individual check item presented in the Lock Screen Readiness Inspector.
struct WallpaperCheckItem: Identifiable, Equatable, Sendable {
    let id: WallpaperCheckID
    let status: WallpaperCheckStatus
    let title: String
    let detail: String
}

/// Full Lock Screen Live Wallpaper readiness report for the current trim window and encoding mode.
struct WallpaperReadinessReport: Equatable, Sendable {
    let ready: Bool
    let score: Int
    let recommendedStartSec: Double
    let recommendedDurationSec: Double
    let recommendedKeyframeSec: Double
    let outputWidth: Int
    let outputHeight: Int
    let outputFPS: Double
    let checks: [WallpaperCheckItem]

    var verdict: WallpaperPassVerdict {
        if !ready { return .fail }
        if score < 85 || checks.contains(where: { $0.status == .warn }) { return .risk }
        return .pass
    }

    /// The report with the measured smoothness. `repaired` clips are exported without their repeated frames.
    func adding(_ motion: FrameMotion, repaired: Bool) -> WallpaperReadinessReport {
        let status = (repaired ? motion.smoothed?.status : nil) ?? motion.status
        let detail: String
        switch status {
        case .pass: detail = L10n.tr("check.motion.pass.detail", motion.totalFrames)
        case .warn: detail = L10n.tr("check.motion.warn.detail", motion.frozenFrames, motion.jumps)
        case .fail: detail = L10n.tr("check.motion.fail.detail", motion.frozenFrames, motion.jumps)
        }
        let item = WallpaperCheckItem(id: .motion, status: status, title: L10n.tr("check.motion.title"), detail: detail)
        return WallpaperReadinessReport(
            ready: ready && status != .fail, score: max(0, score - FrameMotion.penalty(status)),
            recommendedStartSec: recommendedStartSec, recommendedDurationSec: recommendedDurationSec,
            recommendedKeyframeSec: recommendedKeyframeSec,
            outputWidth: outputWidth, outputHeight: outputHeight, outputFPS: outputFPS, checks: checks + [item]
        )
    }

    func addingCondense(speed: Double) -> WallpaperReadinessReport {
        let status: WallpaperCheckStatus = speed > 8.0 ? .fail : (speed > 4.0 ? .warn : .pass)
        let penalty = status == .fail ? 40 : (status == .warn ? 15 : 0)
        let detail: String
        switch status {
        case .pass: detail = L10n.tr("check.condense.pass.detail")
        case .warn: detail = L10n.tr("check.condense.warn.detail")
        case .fail: detail = L10n.tr("check.condense.fail.detail")
        }
        let item = WallpaperCheckItem(
            id: .condense, status: status, title: L10n.tr("check.condense.title"), detail: detail
        )
        let nextScore = max(0, score - penalty)
        return WallpaperReadinessReport(
            ready: ready && status != .fail && nextScore >= 70, score: nextScore,
            recommendedStartSec: recommendedStartSec, recommendedDurationSec: recommendedDurationSec,
            recommendedKeyframeSec: recommendedKeyframeSec,
            outputWidth: outputWidth, outputHeight: outputHeight, outputFPS: outputFPS, checks: checks + [item]
        )
    }
}

/// A single transparent parameter adjustment included in a one-tap Auto-Adjust plan.
struct AutoAdjustChange: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let beforeValue: String
    let afterValue: String
}

/// Computed one-tap plan that brings the current clip into Lock Screen Live Wallpaper compliance.
struct AutoAdjustPlan: Equatable, Sendable {
    let targetStartSec: Double
    let targetDurationSec: Double
    let targetKeyframeSec: Double
    let resizeTo: PixelSize?
    let targetFPS: Double?
    let getsLighter: Bool
    let changes: [AutoAdjustChange]

    var hasChanges: Bool {
        !changes.isEmpty
    }

    var requiresReencode: Bool {
        resizeTo != nil || targetFPS != nil || getsLighter
    }
}

// MARK: - Lock Screen Readiness Evaluator

/// Pure-Foundation Lock Screen Live Wallpaper compatibility rules mirroring
/// `crates/livephoto-core/src/wallpaper.rs`.
enum WallpaperReadiness {
    /// Longest side the Lock Screen can move for a picture of this shape; see `lock_screen_max_side` in wallpaper.rs.
    static func lockScreenMaxSide(width: Int, height: Int) -> Int {
        width * 4 < height * 3 ? 1920 : 2208
    }

    static let lockScreenMinFPS: Double = 24.0
    static let lockScreenMaxFPS: Double = 60.0
    static let lockScreenTargetFPS: Double = 30.0
    static let idealMinDuration: Double = 1.5
    static let idealMaxDuration: Double = 3.0
    static let warnMinDuration: Double = 1.0
    static let warnMaxDuration: Double = 3.5

    /// iOS refuses to load the movie it makes from a clip above this; see `LOCK_SCREEN_MAX_BIT_RATE` in wallpaper.rs.
    static let lockScreenMaxBitRate: Double = 32_000_000
    static let encodedBitRate: Double = 24_000_000

    /// A video that does not tell its size is not blamed, nor one in a format that is always encoded.
    static func isTooHeavy(_ meta: StudioVideoMetadata) -> Bool {
        meta.isPassthroughCompatible && meta.durationSec > 0
            && Double(meta.fileSizeBytes) * 8 / meta.durationSec > lockScreenMaxBitRate
    }

    /// Frame rate the clip should be adjusted to for smooth Lock Screen playback, or `nil` if
    /// already within 24–60.5 fps.
    static func lockScreenFPS(_ fps: Double) -> Double? {
        if !fps.isFinite || fps < lockScreenMinFPS {
            return lockScreenTargetFPS
        } else if fps > lockScreenMaxFPS + 0.5 {
            return lockScreenMaxFPS
        }
        return nil
    }

    /// Even-rounded aspect-preserving size that fits `lockScreenMaxSide`, or `nil`
    /// when the source video already fits.
    static func lockScreenSize(width: Int, height: Int) -> PixelSize? {
        guard width > 0, height > 0 else { return nil }
        let longSide = max(width, height)
        let limit = lockScreenMaxSide(width: width, height: height)
        if longSide <= limit {
            return nil
        }
        let scale = Double(limit) / Double(longSide)
        func even(_ side: Int) -> Int {
            max(2, Int((Double(side) * scale / 2.0).rounded()) * 2)
        }
        return PixelSize(width: even(width), height: even(height))
    }

    /// Evaluates readiness for a video clip window as-is (without implicit resizing or FPS normalization).
    static func evaluate(
        meta: StudioVideoMetadata,
        startSec: Double,
        durationSec: Double,
        keyframeSec: Double
    ) -> WallpaperReadinessReport {
        var checks: [WallpaperCheckItem] = []
        var score = 100

        // 1. Duration sweet spot: 1.5s–3.0s ideal, 1.0s–3.5s warning, else fail
        if durationSec >= idealMinDuration && durationSec <= idealMaxDuration {
            checks.append(WallpaperCheckItem(
                id: .duration,
                status: .pass,
                title: L10n.tr("check.duration.pass.title"),
                detail: L10n.tr("check.duration.pass.detail", durationSec)
            ))
        } else if durationSec >= warnMinDuration && durationSec <= warnMaxDuration {
            score = max(0, score - 15)
            checks.append(WallpaperCheckItem(
                id: .duration,
                status: .warn,
                title: L10n.tr("check.duration.warn.title"),
                detail: L10n.tr("check.duration.warn.detail", durationSec)
            ))
        } else {
            score = max(0, score - 40)
            checks.append(WallpaperCheckItem(
                id: .duration,
                status: .fail,
                title: L10n.tr("check.duration.fail.title"),
                detail: L10n.tr("check.duration.fail.detail", durationSec)
            ))
        }

        // 2. Codec passthrough compatibility
        if meta.isPassthroughCompatible {
            checks.append(WallpaperCheckItem(
                id: .codec,
                status: .pass,
                title: L10n.tr("check.codec.pass.title"),
                detail: L10n.tr("check.codec.pass.detail", meta.codec.uppercased())
            ))
        } else {
            score = max(0, score - 10)
            checks.append(WallpaperCheckItem(
                id: .codec,
                status: .warn,
                title: L10n.tr("check.codec.warn.title"),
                detail: L10n.tr("check.codec.warn.detail", meta.codec.uppercased())
            ))
        }

        // 3. Frame rate continuity (24–60.5 fps)
        if meta.fps >= lockScreenMinFPS && meta.fps <= lockScreenMaxFPS + 0.5 {
            checks.append(WallpaperCheckItem(
                id: .fps,
                status: .pass,
                title: L10n.tr("check.fps.pass.title"),
                detail: L10n.tr("check.fps.pass.detail", meta.fps)
            ))
        } else if meta.fps > lockScreenMaxFPS + 0.5 {
            score = max(0, score - 10)
            checks.append(WallpaperCheckItem(
                id: .fps,
                status: .warn,
                title: L10n.tr("check.fps.high.title"),
                detail: L10n.tr("check.fps.high.detail", meta.fps)
            ))
        } else {
            score = max(0, score - 25)
            checks.append(WallpaperCheckItem(
                id: .fps,
                status: .warn,
                title: L10n.tr("check.fps.low.title"),
                detail: L10n.tr("check.fps.low.detail", meta.fps)
            ))
        }

        // 4. Keyframe placement inside [start, start + duration]
        let relKeyframe = keyframeSec - startSec
        let kfInside = relKeyframe >= -0.001 && relKeyframe <= durationSec + 0.001
        if kfInside {
            checks.append(WallpaperCheckItem(
                id: .keyframe,
                status: .pass,
                title: L10n.tr("check.keyframe.pass.title"),
                detail: L10n.tr("check.keyframe.pass.detail", max(0, relKeyframe))
            ))
        } else {
            score = max(0, score - 35)
            checks.append(WallpaperCheckItem(
                id: .keyframe,
                status: .fail,
                title: L10n.tr("check.keyframe.fail.title"),
                detail: L10n.tr("check.keyframe.fail.detail")
            ))
        }

        // 4b. Apple Lock Screen FRC settling needs ~14 frames before the still cover
        if kfInside {
            let preFrames = max(0.0, relKeyframe) * max(1.0, meta.fps)
            let preCount = Int(preFrames.rounded())
            if preFrames >= 13.5 {
                checks.append(WallpaperCheckItem(
                    id: .leadin,
                    status: .pass,
                    title: L10n.tr("check.leadin.pass.title"),
                    detail: L10n.tr("check.leadin.pass.detail", preCount)
                ))
            } else if preFrames >= 8.0 {
                score = max(0, score - 15)
                checks.append(WallpaperCheckItem(
                    id: .leadin,
                    status: .warn,
                    title: L10n.tr("check.leadin.warn.title"),
                    detail: L10n.tr("check.leadin.warn.detail", preCount)
                ))
            } else {
                score = max(0, score - 40)
                checks.append(WallpaperCheckItem(
                    id: .leadin,
                    status: .fail,
                    title: L10n.tr("check.leadin.fail.title"),
                    detail: L10n.tr("check.leadin.fail.detail", preCount)
                ))
            }
        }

        // 5. Portrait vs Landscape: only information. The Lock Screen moves both.
        if meta.isPortrait {
            checks.append(WallpaperCheckItem(
                id: .aspect,
                status: .pass,
                title: L10n.tr("check.aspect.pass.title"),
                detail: L10n.tr("check.aspect.pass.detail", meta.width, meta.height)
            ))
        } else {
            checks.append(WallpaperCheckItem(
                id: .aspect,
                status: .pass,
                title: L10n.tr("check.aspect.warn.title"),
                detail: L10n.tr("check.aspect.warn.detail", meta.width, meta.height)
            ))
        }

        // 6. Resolution cap (depends on the shape): listed only when exceeded
        if let scaled = lockScreenSize(width: meta.width, height: meta.height) {
            score = max(0, score - 50)
            checks.append(WallpaperCheckItem(
                id: .size,
                status: .fail,
                title: L10n.tr("check.size.fail.title"),
                detail: L10n.tr("check.size.fail.detail", scaled.formatted)
            ))
        }

        // 7. Data rate: listed only when exceeded
        if isTooHeavy(meta) {
            score = max(0, score - 50)
            checks.append(WallpaperCheckItem(
                id: .bitrate,
                status: .fail,
                title: L10n.tr("check.bitrate.fail.title"),
                detail: L10n.tr("check.bitrate.fail.detail")
            ))
        }

        let hasFail = checks.contains(where: { $0.status == .fail })
        let ready = !hasFail && score >= 70

        let recDuration = min(max(meta.durationSec, 0.5), 2.5)
        let recStart = 0.0
        let recKeyframe = min(recStart + recDuration * 0.75, max(0.0, meta.durationSec))

        return WallpaperReadinessReport(
            ready: ready,
            score: score,
            recommendedStartSec: recStart,
            recommendedDurationSec: recDuration,
            recommendedKeyframeSec: recKeyframe,
            outputWidth: meta.width,
            outputHeight: meta.height,
            outputFPS: meta.fps,
            checks: checks
        )
    }

    /// Where the still-image-time of a finished Live Photo lies.
    enum StillPlace: Equatable, Sendable {
        case onFrame
        /// Belongs to no frame, as in photos the iPhone camera takes. That still moves.
        case betweenFrames
        /// Starts just after its frame, so the frame is missed. iOS refuses that.
        case late
        case missing
    }

    /// Judges a finished Live Photo from its own files, like `evaluate_official_live_audit` in live_audit.rs.
    static func evaluateFinished(
        meta: StudioVideoMetadata, stillSec: Double?, place: StillPlace, hasLockScreenData: Bool, hasSameID: Bool
    ) -> WallpaperReadinessReport {
        let base = evaluate(meta: meta, startSec: 0, durationSec: meta.durationSec, keyframeSec: stillSec ?? -1)
        var checks = base.checks.filter { $0.id != .codec && $0.id != .aspect }
        if meta.fps > lockScreenMaxFPS + 0.5, let index = checks.firstIndex(where: { $0.id == .fps }) {
            checks[index] = WallpaperCheckItem(id: .fps, status: .fail, title: checks[index].title, detail: checks[index].detail)
        }
        if place == .late || place == .betweenFrames, let index = checks.firstIndex(where: { $0.id == .keyframe && $0.status == .pass }) {
            checks[index] = place == .late
                ? WallpaperCheckItem(id: .keyframe, status: .fail, title: L10n.tr("check.still.late.title"), detail: L10n.tr("check.still.late.detail"))
                : WallpaperCheckItem(id: .keyframe, status: .warn, title: L10n.tr("check.still.between.title"), detail: L10n.tr("check.still.between.detail"))
        }
        let detail: String
        if !hasLockScreenData {
            detail = L10n.tr("check.metadata.missing")
        } else if !hasSameID {
            detail = L10n.tr("check.metadata.otherID")
        } else {
            detail = L10n.tr("check.metadata.pass")
        }
        checks.append(WallpaperCheckItem(
            id: .metadata, status: hasLockScreenData && hasSameID ? .pass : .fail, title: L10n.tr("check.metadata.title"), detail: detail
        ))
        return WallpaperReadinessReport(
            ready: !checks.contains { $0.status == .fail }, score: base.score,
            recommendedStartSec: 0, recommendedDurationSec: base.recommendedDurationSec, recommendedKeyframeSec: base.recommendedKeyframeSec,
            outputWidth: meta.width, outputHeight: meta.height, outputFPS: meta.fps, checks: checks
        )
    }

    /// Evaluates readiness respecting whether the user enabled `keepOriginal` (lossless passthrough)
    /// or allows automatic Lock Screen size/FPS adaptation.
    static func evaluateUnedited(
        meta: StudioVideoMetadata,
        startSec: Double,
        durationSec: Double,
        keyframeSec: Double,
        keepOriginal: Bool
    ) -> WallpaperReadinessReport {
        if !keepOriginal {
            let resized = lockScreenSize(width: meta.width, height: meta.height)
            let adjustedFPS = lockScreenFPS(meta.fps)
            if resized != nil || adjustedFPS != nil || isTooHeavy(meta) {
                let size = resized ?? PixelSize(width: meta.width, height: meta.height)
                let fps = adjustedFPS ?? meta.fps
                let adjustedMeta = StudioVideoMetadata(
                    url: meta.url,
                    fileName: meta.fileName,
                    fileSizeBytes: 0, // the encoder sets the data rate
                    durationSec: meta.durationSec,
                    width: size.width,
                    height: size.height,
                    fps: fps,
                    codec: "hevc",
                    isPassthroughCompatible: true,
                    isHDR: meta.isHDR,
                    rotationDegrees: meta.rotationDegrees,
                    hasAudio: meta.hasAudio
                )
                let base = evaluate(
                    meta: adjustedMeta,
                    startSec: startSec,
                    durationSec: durationSec,
                    keyframeSec: keyframeSec
                )
                let replacedChecks = base.checks.map { item -> WallpaperCheckItem in
                    guard item.id == .codec else { return item }
                    if let resized {
                        return WallpaperCheckItem(
                            id: .resize,
                            status: .pass,
                            title: L10n.tr("check.resize.pass.title"),
                            detail: L10n.tr("check.resize.pass.detail", resized.formatted, meta.width, meta.height)
                        )
                    } else if adjustedFPS == nil {
                        return WallpaperCheckItem(
                            id: .lighter,
                            status: .pass,
                            title: L10n.tr("check.lighter.pass.title"),
                            detail: L10n.tr("check.lighter.pass.detail")
                        )
                    } else {
                        return WallpaperCheckItem(
                            id: .autofix,
                            status: .pass,
                            title: L10n.tr("check.autofix.pass.title"),
                            detail: L10n.tr("check.autofix.pass.detail", fps)
                        )
                    }
                }
                return WallpaperReadinessReport(
                    ready: base.ready,
                    score: base.score,
                    recommendedStartSec: base.recommendedStartSec,
                    recommendedDurationSec: base.recommendedDurationSec,
                    recommendedKeyframeSec: base.recommendedKeyframeSec,
                    outputWidth: size.width,
                    outputHeight: size.height,
                    outputFPS: fps,
                    checks: replacedChecks
                )
            }
        }
        return evaluate(meta: meta, startSec: startSec, durationSec: durationSec, keyframeSec: keyframeSec)
    }

    /// Computes a transparent one-tap Auto-Adjust plan summarizing every change that will be applied.
    static func buildAutoAdjustPlan(
        meta: StudioVideoMetadata,
        startSec: Double,
        durationSec: Double,
        keyframeSec: Double,
        keepOriginal: Bool
    ) -> AutoAdjustPlan {
        var changes: [AutoAdjustChange] = []
        let total = max(0.1, meta.durationSec)

        var targetDuration = durationSec
        var targetStart = max(0.0, min(startSec, max(0.0, total - 0.1)))

        if durationSec < idealMinDuration || durationSec > idealMaxDuration {
            let desired: Double
            if total >= idealMinDuration {
                desired = min(2.5, total)
            } else {
                desired = total
            }
            if abs(desired - durationSec) >= 0.05 {
                changes.append(AutoAdjustChange(
                    id: "duration",
                    label: L10n.tr("autofix.duration"),
                    beforeValue: String(format: "%.2fs", durationSec),
                    afterValue: String(format: "%.2fs", desired)
                ))
                targetDuration = desired
            }
        }

        let maxStart = max(0.0, total - targetDuration)
        if targetStart > maxStart {
            targetStart = maxStart
        }

        var targetKeyframe = keyframeSec
        let relKf = keyframeSec - targetStart
        let preFrames = max(0.0, relKf) * max(1.0, meta.fps)
        if relKf < 0.0 || relKf > targetDuration || preFrames < 13.5 {
            let idealKf = min(total, targetStart + targetDuration * 0.75)
            if abs(idealKf - keyframeSec) >= 0.05 {
                changes.append(AutoAdjustChange(
                    id: "keyframe",
                    label: L10n.tr("autofix.keyframe"),
                    beforeValue: String(format: "%.2fs", keyframeSec),
                    afterValue: String(format: "%.2fs", idealKf)
                ))
                targetKeyframe = idealKf
            }
        }

        let resizeTo = lockScreenSize(width: meta.width, height: meta.height)
        if let resizeTo {
            changes.append(AutoAdjustChange(
                id: "size",
                label: L10n.tr("autofix.size"),
                beforeValue: "\(meta.width)×\(meta.height)",
                afterValue: L10n.tr("autofix.sizeAfter", resizeTo.formatted)
            ))
        }

        let targetFPS = lockScreenFPS(meta.fps)
        if let targetFPS {
            changes.append(AutoAdjustChange(
                id: "fps",
                label: L10n.tr("autofix.fps"),
                beforeValue: String(format: "%.1f fps", meta.fps),
                afterValue: String(format: "%.0f fps", targetFPS)
            ))
        }

        let getsLighter = isTooHeavy(meta)
        if keepOriginal && (resizeTo != nil || targetFPS != nil || getsLighter) {
            changes.append(AutoAdjustChange(
                id: "mode",
                label: L10n.tr("autofix.mode"),
                beforeValue: L10n.tr("autofix.modeBefore"),
                afterValue: L10n.tr("autofix.modeAfter")
            ))
        }

        return AutoAdjustPlan(
            targetStartSec: targetStart,
            targetDurationSec: targetDuration,
            targetKeyframeSec: targetKeyframe,
            resizeTo: resizeTo,
            targetFPS: targetFPS,
            getsLighter: getsLighter,
            changes: changes
        )
    }
}
