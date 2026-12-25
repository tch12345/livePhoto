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

/// Identifier of each Lock Screen compatibility rule (mirrors `crates/livephoto-core/src/wallpaper.rs`).
enum WallpaperCheckID: String, Codable, Equatable, Sendable {
    case duration
    case codec
    case resize
    case autofix
    case fps
    case keyframe
    case aspect
    case size
}

/// Individual check item presented in the Lock Screen Readiness Inspector.
struct WallpaperCheckItem: Identifiable, Equatable, Sendable {
    let id: WallpaperCheckID
    let status: WallpaperCheckStatus
    let titleCN: String
    let titleEN: String
    let detailCN: String
    let detailEN: String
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
}

/// A single transparent parameter adjustment included in a one-tap Auto-Adjust plan.
struct AutoAdjustChange: Identifiable, Equatable, Sendable {
    let id: String
    let labelCN: String
    let labelEN: String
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
    let changes: [AutoAdjustChange]

    var hasChanges: Bool {
        !changes.isEmpty
    }

    var requiresReencode: Bool {
        resizeTo != nil || targetFPS != nil
    }
}

// MARK: - Lock Screen Readiness Evaluator

/// Pure-Foundation Lock Screen Live Wallpaper compatibility rules mirroring
/// `crates/livephoto-core/src/wallpaper.rs`.
enum WallpaperReadiness {
    static let lockScreenLongSide = 1920
    static let lockScreenShortSide = 1440
    static let lockScreenMinFPS: Double = 24.0
    static let lockScreenMaxFPS: Double = 60.0
    static let lockScreenTargetFPS: Double = 30.0
    static let idealMinDuration: Double = 1.5
    static let idealMaxDuration: Double = 3.0
    static let warnMinDuration: Double = 1.0
    static let warnMaxDuration: Double = 3.5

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

    /// Even-rounded aspect-preserving size that fits inside 1920×1440 (or 1440×1920), or `nil`
    /// when the source video already fits.
    static func lockScreenSize(width: Int, height: Int) -> PixelSize? {
        guard width > 0, height > 0 else { return nil }
        let longSide = max(width, height)
        let shortSide = min(width, height)
        if longSide <= lockScreenLongSide && shortSide <= lockScreenShortSide {
            return nil
        }
        let scale = min(
            Double(lockScreenLongSide) / Double(longSide),
            Double(lockScreenShortSide) / Double(shortSide)
        )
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
                titleCN: "黄金锁屏时长",
                titleEN: "Ideal Duration",
                detailCN: String(format: "%.2fs（位于 1.5–3.0s 最佳区间）", durationSec),
                detailEN: String(format: "%.2fs (in 1.5–3.0s sweet spot)", durationSec)
            ))
        } else if durationSec >= warnMinDuration && durationSec <= warnMaxDuration {
            score = max(0, score - 15)
            checks.append(WallpaperCheckItem(
                id: .duration,
                status: .warn,
                titleCN: "时长偏离推荐区间",
                titleEN: "Duration Outside Ideal",
                detailCN: String(format: "%.2fs，建议调整至 1.5–3.0s", durationSec),
                detailEN: String(format: "%.2fs; 1.5–3.0s is most reliable", durationSec)
            ))
        } else {
            score = max(0, score - 40)
            checks.append(WallpaperCheckItem(
                id: .duration,
                status: .fail,
                titleCN: "时长不适合锁屏",
                titleEN: "Duration Too Short or Long",
                detailCN: String(format: "%.2fs，锁屏壁纸需控制在 1.5–3.0s", durationSec),
                detailEN: String(format: "%.2fs; Lock Screen works best at 1.5–3.0s", durationSec)
            ))
        }

        // 2. Codec passthrough compatibility
        if meta.isPassthroughCompatible {
            checks.append(WallpaperCheckItem(
                id: .codec,
                status: .pass,
                titleCN: "原画无损直通",
                titleEN: "Lossless Passthrough",
                detailCN: "\(meta.codec.uppercased()) 原流直出，零重编码损耗",
                detailEN: "\(meta.codec.uppercased()) stream copied without re-encoding"
            ))
        } else {
            score = max(0, score - 10)
            checks.append(WallpaperCheckItem(
                id: .codec,
                status: .warn,
                titleCN: "需转码为 HEVC",
                titleEN: "Will Encode as HEVC",
                detailCN: "源编码 \(meta.codec.uppercased()) 不支持直通，将高质量重编码",
                detailEN: "Source \(meta.codec.uppercased()) will be encoded once to HEVC"
            ))
        }

        // 3. Frame rate continuity (24–60.5 fps)
        if meta.fps >= lockScreenMinFPS && meta.fps <= lockScreenMaxFPS + 0.5 {
            checks.append(WallpaperCheckItem(
                id: .fps,
                status: .pass,
                titleCN: "帧率流畅达标",
                titleEN: "Smooth Frame Rate",
                detailCN: String(format: "%.0f fps（24–60 fps 标准范围）", meta.fps),
                detailEN: String(format: "%.0f fps (within 24–60 fps)", meta.fps)
            ))
        } else if meta.fps > lockScreenMaxFPS + 0.5 {
            score = max(0, score - 10)
            checks.append(WallpaperCheckItem(
                id: .fps,
                status: .warn,
                titleCN: "高帧率建议降至 60 fps",
                titleEN: "High Frame Rate",
                detailCN: String(format: "当前 %.0f fps，自动适配会平滑降至 60 fps", meta.fps),
                detailEN: String(format: "%.0f fps; Auto-Adjust normalizes to 60 fps", meta.fps)
            ))
        } else {
            score = max(0, score - 25)
            checks.append(WallpaperCheckItem(
                id: .fps,
                status: .warn,
                titleCN: "低帧率建议升至 30 fps",
                titleEN: "Low Frame Rate",
                detailCN: String(format: "当前 %.1f fps，自动适配会补齐至 30 fps", meta.fps),
                detailEN: String(format: "%.1f fps; Auto-Adjust normalizes to 30 fps", meta.fps)
            ))
        }

        // 4. Keyframe placement inside [start, start + duration]
        let relKeyframe = keyframeSec - startSec
        if relKeyframe >= -0.001 && relKeyframe <= durationSec + 0.001 {
            checks.append(WallpaperCheckItem(
                id: .keyframe,
                status: .pass,
                titleCN: "封面帧精准对齐",
                titleEN: "Cover Frame Aligned",
                detailCN: String(format: "位于片段第 %.2fs，全分辨率封面直出", max(0, relKeyframe)),
                detailEN: String(format: "At +%.2fs inside clip (full-res still)", max(0, relKeyframe))
            ))
        } else {
            score = max(0, score - 35)
            checks.append(WallpaperCheckItem(
                id: .keyframe,
                status: .fail,
                titleCN: "封面帧超出片段范围",
                titleEN: "Cover Frame Outside Clip",
                detailCN: "请将封面帧移回起止时间区间内",
                detailEN: "Move the cover frame inside the selected trim range"
            ))
        }

        // 5. Portrait vs Landscape
        if meta.isPortrait {
            checks.append(WallpaperCheckItem(
                id: .aspect,
                status: .pass,
                titleCN: "竖屏构图匹配",
                titleEN: "Portrait Framing",
                detailCN: "\(meta.width)×\(meta.height) 适合手机锁屏",
                detailEN: "\(meta.width)×\(meta.height) fits portrait Lock Screen"
            ))
        } else {
            score = max(0, score - 10)
            checks.append(WallpaperCheckItem(
                id: .aspect,
                status: .warn,
                titleCN: "横屏视频（锁屏会裁剪两侧）",
                titleEN: "Landscape Video",
                detailCN: "\(meta.width)×\(meta.height) 仍可设为壁纸，锁屏会自动居中裁切",
                detailEN: "\(meta.width)×\(meta.height) works, cropped to center on Lock Screen"
            ))
        }

        // 6. Resolution cap (1920x1440): listed only when exceeded
        if let scaled = lockScreenSize(width: meta.width, height: meta.height) {
            score = max(0, score - 50)
            checks.append(WallpaperCheckItem(
                id: .size,
                status: .fail,
                titleCN: "视频分辨率超出锁屏上限",
                titleEN: "Exceeds Lock Screen Size Limit",
                detailCN: "iOS 锁屏拒绝 ≥4K 视频；关闭「保留原流」将自动适配为 \(scaled.formatted)（封面仍保持原画）",
                detailEN: "Lock Screen rejects ≥4K video; Auto-Adjust scales video to \(scaled.formatted) while keeping full-res still"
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
            if resized != nil || adjustedFPS != nil {
                let size = resized ?? PixelSize(width: meta.width, height: meta.height)
                let fps = adjustedFPS ?? meta.fps
                let adjustedMeta = StudioVideoMetadata(
                    url: meta.url,
                    fileName: meta.fileName,
                    fileSizeBytes: meta.fileSizeBytes,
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
                            titleCN: "智能锁屏分辨率适配",
                            titleEN: "Lock Screen Size Fit",
                            detailCN: "视频将单次编码为 \(resized.formatted) HEVC，封面保持 \(meta.width)×\(meta.height) 原画",
                            detailEN: "Video scaled once to \(resized.formatted) HEVC; still stays \(meta.width)×\(meta.height)"
                        )
                    } else {
                        return WallpaperCheckItem(
                            id: .autofix,
                            status: .pass,
                            titleCN: "智能帧率适配",
                            titleEN: "Frame Rate Normalized",
                            detailCN: String(format: "视频将平滑适配至 %.0f fps HEVC（单次编码）", fps),
                            detailEN: String(format: "Normalized once to %.0f fps HEVC for Lock Screen", fps)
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
                    labelCN: "片段时长",
                    labelEN: "Clip Duration",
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
        if relKf < 0.0 || relKf > targetDuration {
            let idealKf = min(total, targetStart + targetDuration * 0.75)
            changes.append(AutoAdjustChange(
                id: "keyframe",
                labelCN: "封面帧",
                labelEN: "Cover Frame",
                beforeValue: String(format: "%.2fs", keyframeSec),
                afterValue: String(format: "%.2fs", idealKf)
            ))
            targetKeyframe = idealKf
        }

        let resizeTo = lockScreenSize(width: meta.width, height: meta.height)
        if let resizeTo {
            changes.append(AutoAdjustChange(
                id: "size",
                labelCN: "锁屏视频尺寸",
                labelEN: "Video Size",
                beforeValue: "\(meta.width)×\(meta.height)",
                afterValue: "\(resizeTo.formatted)（封面保持原画）"
            ))
        }

        let targetFPS = lockScreenFPS(meta.fps)
        if let targetFPS {
            changes.append(AutoAdjustChange(
                id: "fps",
                labelCN: "视频帧率",
                labelEN: "Frame Rate",
                beforeValue: String(format: "%.1f fps", meta.fps),
                afterValue: String(format: "%.0f fps", targetFPS)
            ))
        }

        if keepOriginal && (resizeTo != nil || targetFPS != nil) {
            changes.append(AutoAdjustChange(
                id: "mode",
                labelCN: "编码模式",
                labelEN: "Output Mode",
                beforeValue: "仅原流直通 / Passthrough",
                afterValue: "智能锁屏适配 / Auto-Fit"
            ))
        }

        return AutoAdjustPlan(
            targetStartSec: targetStart,
            targetDurationSec: targetDuration,
            targetKeyframeSec: targetKeyframe,
            resizeTo: resizeTo,
            targetFPS: targetFPS,
            changes: changes
        )
    }
}
