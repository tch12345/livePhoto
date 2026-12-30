import CoreGraphics
import Foundation

// MARK: - Studio Video Metadata & Size Types

/// Even-dimension pixel size used for Lock Screen video scaling calculations.
struct PixelSize: Equatable, Hashable, Codable, Sendable {
    let width: Int
    let height: Int

    init(width: Int, height: Int) { (self.width, self.height) = (width, height) }
    init(_ size: VideoSize) { self.init(width: Int(size.width), height: Int(size.height)) }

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

    /// What the rules of the Rust core need. `size` is the one after turning.
    func facts(size: PixelSize? = nil) -> ClipFacts {
        ClipFacts(
            width: Int32(size?.width ?? width), height: Int32(size?.height ?? height), fps: fps, durationSec: durationSec,
            fileSizeBytes: fileSizeBytes, isPassthroughCompatible: isPassthroughCompatible
        )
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

/// Outcome of a single Lock Screen Live Wallpaper rule check, as the Rust core judges it.
typealias WallpaperCheckStatus = CheckStatus

extension Verdict {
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

/// The checks the app has words for. The names are those of `crates/livephoto-core/src/wallpaper.rs`.
enum WallpaperCheckID: String, Equatable, Sendable {
    case duration, codec, resize, autofix, lighter, edit, fps, keyframe, leadin, aspect, size, bitrate, condense, motion
    /// Only in a finished Live Photo.
    case metadata, date
}

/// Individual check item presented in the Lock Screen Readiness Inspector.
struct WallpaperCheckItem: Identifiable, Equatable, Sendable {
    let id: WallpaperCheckID
    let status: WallpaperCheckStatus
    let title: String
    let detail: String
}

/// The answer of the Rust core in the words of the app.
struct WallpaperReadinessReport: Equatable, Sendable {
    let verdict: Verdict
    let score: Int
    let checks: [WallpaperCheckItem]

    var ready: Bool { verdict != .fail }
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
    let changes: [AutoAdjustChange]

    var hasChanges: Bool {
        !changes.isEmpty
    }
}

// MARK: - Lock Screen Readiness

/// Asks the Rust core whether the Lock Screen will move a clip, and words its answers. No rule lives here.
enum WallpaperReadiness {
    static let limits = lockScreenLimits()

    /// Judges the clip as it will be written.
    static func evaluate(
        meta: StudioVideoMetadata, startSec: Double, durationSec: Double, keyframeSec: Double,
        edit: ClipEdit, keepOriginal: Bool, motion: FrameMotion? = nil
    ) -> WallpaperReadinessReport {
        let size = edit.turnedSize(width: meta.width, height: meta.height)
        let report = evaluateClip(
            video: meta.facts(size: size), startSec: startSec, durationSec: durationSec, keyframeSec: keyframeSec,
            choices: edit.choices(keepsOriginal: keepOriginal), motion: motion
        )
        let clip = timedClip(timing: edit.timing(duration: durationSec, cover: keyframeSec - startSec))
        let words = Words(
            source: size, codec: meta.codec, output: PixelSize(report.outputSize), fps: report.outputFps,
            durationSec: clip.duration, coverSec: clip.cover, motion: motion,
            fittingSize: neededAdaptation(video: meta.facts(size: size)).size.map(PixelSize.init)
        )
        return WallpaperReadinessReport(verdict: report.verdict, score: Int(report.score), checks: report.checks.compactMap { check in
            WallpaperCheckID(rawValue: check.id).flatMap { words.item($0, check.status) }
        })
    }

    /// Computes a transparent one-tap Auto-Adjust plan summarizing every change that will be applied.
    static func buildAutoAdjustPlan(
        meta: StudioVideoMetadata, startSec: Double, durationSec: Double, keyframeSec: Double, edit: ClipEdit, keepOriginal: Bool
    ) -> AutoAdjustPlan {
        let size = edit.turnedSize(width: meta.width, height: meta.height)
        let fix = fixForLockScreen(
            video: meta.facts(size: size), startSec: startSec, durationSec: durationSec, keyframeSec: keyframeSec,
            choices: edit.choices(keepsOriginal: keepOriginal)
        )
        var changes: [AutoAdjustChange] = []
        func change(_ id: String, from before: String, to after: String) {
            changes.append(AutoAdjustChange(id: id, label: L10n.tr("autofix.\(id)"), beforeValue: before, afterValue: after))
        }
        func seconds(_ value: Double) -> String { String(format: "%.2fs", value) }
        if fix.durationSec != durationSec { change("duration", from: seconds(durationSec), to: seconds(fix.durationSec)) }
        if fix.keyframeSec != keyframeSec { change("keyframe", from: seconds(keyframeSec), to: seconds(fix.keyframeSec)) }
        let needed = fix.adaptation
        if let fitting = needed.size.map(PixelSize.init) {
            change("size", from: size.formatted, to: L10n.tr("autofix.sizeAfter", fitting.formatted))
        }
        if let fps = needed.fps { change("fps", from: String(format: "%.1f fps", meta.fps), to: String(format: "%.0f fps", fps)) }
        if keepOriginal, needed.size != nil || needed.fps != nil || needed.lighter {
            change("mode", from: L10n.tr("autofix.modeBefore"), to: L10n.tr("autofix.modeAfter"))
        }
        return AutoAdjustPlan(
            targetStartSec: fix.startSec, targetDurationSec: fix.durationSec, targetKeyframeSec: fix.keyframeSec, changes: changes
        )
    }

    /// The audit of a finished Live Photo, in the same words as the checks in the Studio.
    static func report(on audit: LiveAudit, meta: StudioVideoMetadata, motion: FrameMotion?) -> WallpaperReadinessReport {
        let words = Words(
            source: PixelSize(width: meta.width, height: meta.height), codec: meta.codec,
            output: PixelSize(width: meta.width, height: meta.height), fps: meta.fps,
            durationSec: meta.durationSec, coverSec: audit.stillSec ?? 0, motion: motion,
            fittingSize: neededAdaptation(video: meta.facts()).size.map(PixelSize.init),
            leadInFrames: audit.leadInFrames.map(Int.init)
        )
        let status = Dictionary(audit.flags.map { ($0.id, $0.status) }, uniquingKeysWith: { first, _ in first })
        func item(_ flag: String, _ id: WallpaperCheckID) -> WallpaperCheckItem? {
            status[flag].flatMap { words.item(id, $0) }
        }

        // Two flags are about the main frame: whether it lies in the movie, and whether it is exactly on a frame.
        let main: WallpaperCheckItem?
        if status["keyframe_oob"] == .fail {
            main = words.item(.keyframe, .fail)
        } else {
            switch status["invalid_time_range"] {
            case .fail: main = WallpaperCheckItem(id: .keyframe, status: .fail, title: L10n.tr("check.still.late.title"), detail: L10n.tr("check.still.late.detail"))
            case .warn: main = WallpaperCheckItem(id: .keyframe, status: .warn, title: L10n.tr("check.still.between.title"), detail: L10n.tr("check.still.between.detail"))
            default: main = words.item(.keyframe, .pass)
            }
        }
        let data = status["metadata_integrity"].map { found in
            WallpaperCheckItem(id: .metadata, status: found, title: L10n.tr("check.metadata.title"), detail: L10n.tr(
                found == .pass ? "check.metadata.pass" : audit.hasLockScreenData ? "check.metadata.otherID" : "check.metadata.missing"
            ))
        }
        let checks = [
            item("duration_gating", .duration), item("fps_gating", .fps), main, item("frc_leadin", .leadin),
            item("resolution_gating", .size), item("bitrate_gating", .bitrate), item("timestamp_integrity", .date), data,
            item("video_quality_gating", .motion),
        ]
        return WallpaperReadinessReport(verdict: audit.verdict, score: Int(audit.score), checks: checks.compactMap { $0 })
    }

    /// The numbers that the texts of the checks mention.
    private struct Words {
        /// The size of the video, turned as in the clip, and the one it is written with.
        let source: PixelSize
        let codec: String
        let output: PixelSize
        let fps: Double
        /// Of the finished clip.
        let durationSec: Double
        let coverSec: Double
        let motion: FrameMotion?
        /// The largest size of this shape that the Lock Screen moves, when the video is larger.
        let fittingSize: PixelSize?
        /// Counted in a finished movie.
        var leadInFrames: Int?

        /// nil for what is not worth a line.
        func item(_ id: WallpaperCheckID, _ status: CheckStatus) -> WallpaperCheckItem? {
            func make(_ key: String, _ arguments: CVarArg...) -> WallpaperCheckItem {
                WallpaperCheckItem(
                    id: id, status: status, title: L10n.tr("check.\(key).title"),
                    detail: String(format: L10n.tr("check.\(key).detail"), arguments: arguments)
                )
            }
            let result = status == .pass ? "pass" : status == .warn ? "warn" : "fail"
            switch id {
            case .duration: return make("duration.\(result)", durationSec)
            case .codec: return make(status == .pass ? "codec.pass" : "codec.warn", codec.uppercased())
            case .resize: return make("resize.pass", output.formatted, source.width, source.height)
            case .autofix: return make("autofix.pass", fps)
            case .lighter: return make("lighter.pass")
            case .edit: return make("edit.pass", output.formatted)
            case .fps: return make(status == .pass ? "fps.pass" : fps > WallpaperReadiness.limits.maxFps ? "fps.high" : "fps.low", fps)
            case .keyframe: return make(status == .pass ? "keyframe.pass" : "keyframe.fail", max(0, coverSec))
            case .leadin: return make("leadin.\(result)", leadInFrames ?? Int((max(0, coverSec) * max(1, fps)).rounded()))
            case .aspect:
                // Only information: the Lock Screen moves landscape too.
                let key = output.height >= output.width ? "check.aspect.pass" : "check.aspect.warn"
                return WallpaperCheckItem(
                    id: .aspect, status: .pass, title: L10n.tr("\(key).title"), detail: L10n.tr("\(key).detail", output.width, output.height)
                )
            case .size: return status == .pass ? nil : make("size.fail", (fittingSize ?? output).formatted)
            case .bitrate: return status == .pass ? nil : make("bitrate.fail")
            case .condense:
                return WallpaperCheckItem(id: id, status: status, title: L10n.tr("check.condense.title"), detail: L10n.tr("check.condense.\(result).detail"))
            case .motion:
                guard let motion else { return nil }
                let detail = status == .pass
                    ? L10n.tr("check.motion.pass.detail", Int(motion.totalFrames))
                    : L10n.tr("check.motion.\(result).detail", Int(motion.frozenFrames), Int(motion.jumps))
                return WallpaperCheckItem(id: id, status: status, title: L10n.tr("check.motion.title"), detail: detail)
            case .date:
                return WallpaperCheckItem(id: id, status: status, title: L10n.tr("check.date.title"), detail: L10n.tr("check.date.\(result)"))
            case .metadata: return nil // worded by `report`, which knows what is wrong
            }
        }
    }
}
