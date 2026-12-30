import AVFoundation
import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import ImageIO
import UniformTypeIdentifiers
import VideoToolbox

// Renders the user's framing and settling choices into a phone-shaped movie. The normal Live Photo
// conversion then runs on that movie without encoding it again.

/// How one video is placed in its part of a collage. `PanelFraming` in crates/livephoto-core.
struct PanelFraming: Decodable {
    var zoom = 1.0
    var offset_x = 0.0
    var offset_y = 0.0
    var cover_sec: Double? = nil
    /// Of an added video. The main one is turned by `WallpaperEdit.turn`.
    var quarter_turns = 0
    var mirrored = false

    var turn: Turn { Turn(quarters: quarter_turns, mirrored: mirrored) }
}

/// `read_divider` in crates/livephoto-core: 2 when half of the video is enough for its panel.
@_silgen_name("lp_read_divider")
private func lp_read_divider(_ width: Double, _ height: Double, _ panelWidth: Double, _ panelHeight: Double, _ zoom: Double) -> UInt32

private func readDivider(_ video: LoadedAssetMetadata, turn: Turn, panel: CGSize, zoom: Double) -> Int {
    let upright = video.naturalSize.applying(video.preferredTransform)
    let (width, height) = (Double(abs(upright.width)), Double(abs(upright.height)))
    let isOnSide = turn.quarters % 2 == 1
    return Int(lp_read_divider(isOnSide ? height : width, isOnSide ? width : height, panel.width, panel.height, zoom))
}

/// Same start phase offset as `panel_start_offset` in crates/livephoto-core/src/models.rs.
private func panelStartOffset(coverSec: Double, clipCover: Double, duration: Double) -> Double {
    let d = max(0.05, duration)
    let target = min(max(0, coverSec), max(0, d - 0.05))
    let rem = (target - max(0, clipCover)).truncatingRemainder(dividingBy: d)
    return rem < 0 ? rem + d : rem
}

enum WakeFit: UInt32 {
    case off = 0
    case clip = 1
    case wake = 2
}

struct WallpaperEdit {
    /// 1 fills the screen; smaller shows more of the video.
    let zoom: Double
    /// Movement from the centre, as a share of the screen width and height. Positive is right and down.
    let offsetX: Double
    let offsetY: Double
    let blurredBackground: Bool
    /// Strength of the motion curve. 0 keeps the original speed.
    let settle: Double
    /// How longer clips are condensed for the Lock Screen (`off`, `clip` = target length, `wake` = yellow 14-frame window).
    var wakeFit = WakeFit.off
    /// Target output duration in seconds when `wakeFit` is active (`1.5...3.0`).
    var wakeTargetSec = 1.5
    var motionCurve = MotionCurve.easeOut
    var playback = Playback.forward
    var turn = Turn()
    let canvas: CGSize
    /// One or two more videos, shown with the main one. The framing above does not apply to a collage.
    var collage: [URL] = []
    /// Side by side instead of one above the other.
    var collageColumns = false
    /// Framing of each collage video, the main one first. A missing entry fills its panel.
    var collagePanels: [PanelFraming] = []
    /// Stops the movement at the edge of the picture, so no empty strip appears.
    var staysInside = false
}

private struct EditPayload: Codable {
    let video_path: String
    let duration_sec: Double
    let keyframe_sec: Double
    let source_keyframe_sec: Double
}

/// Turns a picture clockwise by quarter turns, then mirrors it left to right. `ClipEdit` in crates/livephoto-core.
struct Turn {
    var quarters = 0
    var mirrored = false

    func apply(_ picture: CIImage) -> CIImage {
        let turned = picture.oriented([.up, .right, .down, .left][quarters % 4])
        return mirrored ? turned.oriented(.upMirrored) : turned
    }
}

/// In which direction the clip plays. `Playback` in crates/livephoto-core, tested there.
enum Playback: String {
    case forward, reverse, boomerang

    /// Which frame of `times` is shown when.
    func plan(_ times: [Double], length: Double) -> [(index: Int, time: Double)] {
        switch self {
        case .forward: return times.enumerated().map { ($0.offset, $0.element) }
        case .reverse:
            return times.indices.reversed().map { index in
                (index, max(0, length - (index + 1 < times.count ? times[index + 1] : length)))
            }
        case .boomerang:
            guard let turn = times.lastIndex(where: { $0 <= length / 2 + 0.001 }) else { return [] }
            return (0...turn).map { ($0, times[$0]) }
                + (0..<turn).reversed().map { ($0, 2 * times[turn] - times[$0]) }
        }
    }
}

/// How the speed changes on the way into the cover frame. `MotionCurve` in crates/livephoto-core.
enum MotionCurve: String {
    case easeOut = "ease_out"
    case easeIn = "ease_in"
    case easeInOut = "ease_in_out"

    /// The share of the way shown after a share of the time.
    func progress(_ strength: Double, _ share: Double) -> Double {
        let x = max(0, min(share, 1))
        switch self {
        case .easeOut: return (1 + strength) * x - strength * x * x
        case .easeIn: return (1 - strength) * x + strength * x * x
        case .easeInOut:
            return x < 0.5
                ? MotionCurve.easeIn.progress(strength, 2 * x) / 2
                : 0.5 + MotionCurve.easeOut.progress(strength, 2 * x - 1) / 2
        }
    }

    /// Starts behind the cover at the speed this one ends with.
    var afterCover: MotionCurve {
        switch self {
        case .easeOut: return .easeIn
        case .easeIn: return .easeOut
        case .easeInOut: return .easeInOut
        }
    }
}

/// Maps output time to source time. Both sides of the cover keep their length, so the cover frame, the
/// total length and the sound stay in place; only the speed inside each side changes.
/// `ui/app.js` (`settleRate`) plays the preview with the same curve.
struct SettleCurve {
    let duration: Double
    let cover: Double
    let strength: Double
    let curve: MotionCurve

    func sourceTime(_ time: Double) -> Double {
        if time <= cover {
            return cover > 0 ? cover * curve.progress(strength, time / cover) : 0
        }
        let rest = duration - cover
        guard rest > 0 else { return duration }
        return cover + rest * curve.afterCover.progress(strength, (time - cover) / rest)
    }
}

/// `LOCK_SCREEN_ENCODED_BIT_RATE` in crates/livephoto-core. More makes iOS refuse the movie it builds from the clip.
let encodedBitRate = 24_000_000
/// The average alone is only a wish: a very detailed picture came out at 44 Mbit/s. This stops at 30, in bytes for each second.
let encodedRateLimit: [NSNumber] = [3_750_000, 1]

/// The colour space AVFoundation itself uses for Rec. 709 video. `CGColorSpace.itur_709` has a different
/// curve and visibly washes the picture out.
private let videoColorSpace: CGColorSpace = {
    let tags: [CFString: Any] = [
        kCVImageBufferColorPrimariesKey: kCVImageBufferColorPrimaries_ITU_R_709_2,
        kCVImageBufferTransferFunctionKey: kCVImageBufferTransferFunction_ITU_R_709_2,
        kCVImageBufferYCbCrMatrixKey: kCVImageBufferYCbCrMatrix_ITU_R_709_2,
    ]
    return CVImageBufferCreateColorSpaceFromAttachments(tags as CFDictionary)?.takeRetainedValue()
        ?? CGColorSpace(name: CGColorSpace.itur_709)!
}()

private func colorSpace(of buffer: CVPixelBuffer) -> CGColorSpace {
    guard CVBufferHasAttachment(buffer, kCVImageBufferTransferFunctionKey),
          let tags = CVBufferCopyAttachments(buffer, .shouldPropagate),
          let space = CVImageBufferCreateColorSpaceFromAttachments(tags)?.takeRetainedValue() else {
        return videoColorSpace
    }
    return space
}

private final class FrameComposer {
    private let edit: WallpaperEdit
    private let context: CIContext

    init(edit: WallpaperEdit, context: CIContext = CIContext(options: [.cacheIntermediates: false])) {
        (self.edit, self.context) = (edit, context)
    }

    var drawing: FrameDrawing { FrameDrawing(context: context, size: edit.canvas, draw: compose) }

    /// Places a frame on the canvas. Core Image counts y upwards, the edit counts it downwards.
    func compose(_ image: CIImage) -> CIImage {
        let canvas = CGRect(origin: .zero, size: edit.canvas)
        let source = image.extent
        let fill = max(canvas.width / source.width, canvas.height / source.height)

        func placed(scale: CGFloat, dx: CGFloat, dy: CGFloat) -> CIImage {
            image
                .transformed(by: CGAffineTransform(translationX: -source.midX, y: -source.midY))
                .transformed(by: CGAffineTransform(scaleX: scale, y: scale), highQualityDownsample: true)
                .transformed(by: CGAffineTransform(translationX: canvas.midX + dx, y: canvas.midY - dy))
        }

        let scale = fill * edit.zoom
        var (dx, dy) = (edit.offsetX * canvas.width, edit.offsetY * canvas.height)
        if edit.staysInside {
            let roomX = abs(source.width * scale - canvas.width) / 2
            let roomY = abs(source.height * scale - canvas.height) / 2
            dx = min(max(dx, -roomX), roomX)
            dy = min(max(dy, -roomY), roomY)
        }
        let front = placed(scale: scale, dx: dx, dy: dy)
        if front.extent.insetBy(dx: -0.5, dy: -0.5).contains(canvas) {
            return front.clampedToExtent().cropped(to: canvas)
        }
        var back = CIImage(color: .black).cropped(to: canvas)
        if edit.blurredBackground {
            back = placed(scale: fill, dx: 0, dy: 0)
                .clampedToExtent()
                .applyingGaussianBlur(sigma: canvas.width * 0.05)
                .applyingFilter("CIExposureAdjust", parameters: [kCIInputEVKey: -0.6])
                .cropped(to: canvas)
        }
        return front.composited(over: back).cropped(to: canvas)
    }

    func render(_ image: CIImage, into buffer: CVPixelBuffer) {
        CVBufferSetAttachment(buffer, kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2, .shouldPropagate)
        CVBufferSetAttachment(buffer, kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2, .shouldPropagate)
        CVBufferSetAttachment(buffer, kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2, .shouldPropagate)
        context.render(image, to: buffer, bounds: CGRect(origin: .zero, size: edit.canvas), colorSpace: videoColorSpace)
    }
}

/// The frames that are left when repeated ones are taken out, spaced evenly on both sides of the cover.
/// The cover, the clip length and the sound stay where they are.
private struct FrameSchedule {
    let times: [Double]
    private let original: [Double]

    init(kept: [Double], cover: Double, length: Double) {
        let before = kept.firstIndex(of: cover) ?? 0
        let after = kept.count - before
        let first = kept.first ?? 0
        original = kept
        times = kept.indices.map { index in
            index < before
                ? first + (cover - first) * Double(index) / Double(before)
                : cover + (length - cover) * Double(index - before) / Double(after)
        }
    }

    /// nil for a frame that was left out.
    func newTime(of time: Double) -> Double? {
        original.firstIndex { abs($0 - time) < 0.001 }.map { times[$0] }
    }
}

func frameReadFailure(_ detail: String) -> Error { BridgeFailure(code: "read_failed", detail: detail) }

/// One video for `FrameSource`. Every frame is drawn by `composer` as soon as it is decoded.
private func sourceClip(
    asset: AVURLAsset, loaded: LoadedAssetMetadata, range: CMTimeRange, divider: Int, schedule: FrameSchedule?, turn: Turn,
    composer: FrameComposer
) -> FrameSource.Clip {
    let isHDR = loaded.videoFormatDescriptions.first.map {
        let transfer = CMFormatDescriptionGetExtension($0, extensionKey: kCMFormatDescriptionExtension_TransferFunction) as? String
        return transfer == (kCVImageBufferTransferFunction_ITU_R_2100_HLG as String)
            || transfer == (kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String)
    } ?? false
    let orientation: CGImagePropertyOrientation
    switch ((rotationDegrees(from: loaded.preferredTransform) % 360) + 360) % 360 {
    case 90: orientation = .right
    case 180: orientation = .down
    case 270: orientation = .left
    default: orientation = .up
    }
    return FrameSource.Clip(
        asset: asset, track: loaded.videoTrack, range: range, isHDR: isHDR, divider: divider,
        picture: { buffer in
            turn.apply(CIImage(cvPixelBuffer: buffer, options: isHDR ? [.toneMapHDRtoSDR: true] : [.colorSpace: colorSpace(of: buffer)])
                .oriented(orientation))
        },
        newTime: schedule.map { schedule in { schedule.newTime(of: $0) } },
        drawing: composer.drawing
    )
}

/// A collage video. It starts again when it is shorter than the clip, or when phase-shifted to land
/// on its own chosen `cover_sec` at the Live Photo's main frame.
private final class LoopingSource {
    private let clip: FrameSource.Clip
    private let length: Double
    private var source: FrameSource
    private var round = 0
    private let startOffset: Double

    /// `repeated` frames are left out and the others spaced evenly over the part that is used. At `clipCover` seconds of
    /// the clip it shows `coverSec`, when one was chosen.
    init(
        url: URL, clipLength: Double, repeated: [Double], coverSec: Double?, clipCover: Double,
        panel: CGSize, zoom: Double, turn: Turn, composer: FrameComposer
    ) throws {
        let asset = AVURLAsset(url: url)
        let loaded = try loadAssetMetadata(asset)
        length = max(0.1, loaded.durationSec)
        startOffset = coverSec.map { panelStartOffset(coverSec: $0, clipCover: clipCover, duration: loaded.durationSec) } ?? 0
        let used = startOffset > 0.001 ? loaded.durationSec : min(loaded.durationSec, clipLength)
        let range = CMTimeRange(start: .zero, duration: CMTime(seconds: used, preferredTimescale: 600))
        let frames = repeated.isEmpty ? [] : try frameTimes(of: loaded.videoTrack, in: asset, timeRange: range).map(\.start.seconds)
        let kept = frames.filter { frame in !repeated.contains { abs($0 - frame) < 0.001 } }
        let schedule = kept.first.flatMap { kept.count < frames.count ? FrameSchedule(kept: kept, cover: $0, length: used) : nil }
        clip = sourceClip(
            asset: asset, loaded: loaded, range: range, divider: readDivider(loaded, turn: turn, panel: panel, zoom: zoom),
            schedule: schedule, turn: turn, composer: composer
        )
        source = try FrameSource(clip)
    }

    func picture(at time: Double, blended: Bool) throws -> CIImage {
        let shifted = time + startOffset
        let wanted = Int(shifted / length)
        if wanted != round {
            try source.finish()
            source.cancel()
            source = try FrameSource(clip)
            round = wanted
        }
        return try source.picture(at: shifted - Double(wanted) * length, blended: blended)
    }

    func cancel() { source.cancel() }
}

/// Where the videos go, from top to bottom or left to right. The same sizes as `collage_filter` in crates/windows-bridge.
private func collagePanels(count: Int, canvas: CGSize, columns: Bool) -> [CGRect] {
    if columns {
        let width = Int(canvas.width)
        let gap = max(4, Int((canvas.width * 0.008).rounded()) / 2 * 2)
        let usable = width - gap * (count - 1)
        let panel = usable / count / 2 * 2
        let last = (usable - panel * (count - 1)) / 2 * 2
        return (0..<count).map { index in
            CGRect(x: index * (panel + gap), y: 0, width: index == count - 1 ? last : panel, height: Int(canvas.height))
        }
    }
    let height = Int(canvas.height)
    let gap = max(4, Int((canvas.height * 0.00625).rounded()) / 2 * 2)
    let usable = height - gap * (count - 1)
    let panel = usable / count / 2 * 2
    let last = (usable - panel * (count - 1)) / 2 * 2
    return (0..<count).map { index in
        let size = index == count - 1 ? last : panel
        // Core Image counts y upwards.
        return CGRect(x: 0, y: height - index * (panel + gap) - size, width: Int(canvas.width), height: size)
    }
}

private func renderEditedMovie(
    asset: AVURLAsset,
    loaded: LoadedAssetMetadata,
    startSec: Double,
    durationSec: Double,
    keyframeSec: Double,
    edit: WallpaperEdit,
    repeatedFrames: [[Double]],
    outputURL: URL
) throws -> EditPayload {
    func readFailure(_ reader: AVAssetReader?) -> BridgeFailure {
        BridgeFailure(code: "read_failed", detail: reader?.error?.localizedDescription ?? "The source could not be read completely")
    }
    let start = max(0, min(startSec, max(0, loaded.durationSec - 0.1)))
    let length = max(0.5, min(durationSec, max(0.5, loaded.durationSec - start)))
    let range = CMTimeRange(
        start: CMTime(seconds: start, preferredTimescale: 600),
        duration: CMTime(seconds: length, preferredTimescale: 600)
    )
    let frames = try frameTimes(of: loaded.videoTrack, in: asset, timeRange: range)
        .map { CMTimeSubtract($0.start, range.start).seconds }
    let ownRepeats = repeatedFrames.first ?? []
    let kept = ownRepeats.isEmpty ? frames : frames.filter { frame in !ownRepeats.contains { abs($0 - frame) < 0.001 } }
    guard let firstFrame = kept.first else { throw readFailure(nil) }

    // The cover must be one real frame, never a blend of two.
    let wantedCover = max(0, min(keyframeSec - start, length))
    var cover = kept.last { $0 <= wantedCover + 0.001 } ?? firstFrame
    var sourceCover = cover
    let schedule = kept.count < frames.count ? FrameSchedule(kept: kept, cover: cover, length: length) : nil
    var shownTimes = schedule?.times ?? frames
    var plan: [(source: Double, shown: Double)]?
    if edit.playback != .forward {
        let order = edit.playback.plan(shownTimes, length: length).filter { $0.time < length - 0.001 }
        shownTimes = order.map(\.time)
        plan = order.map { (kept[$0.index], $0.time) }
        guard let shown = plan?.last(where: { $0.shown <= wantedCover + 0.001 }) ?? plan?.first else { throw readFailure(nil) }
        (sourceCover, cover) = shown
    }

    // `wakeFit == .clip` condenses > target into `wakeTargetSec` at 24 fps (widest 14-frame Lock Screen window = 0.583 s);
    // `wakeFit == .wake` packs ~92% of 0->cover (with curve) into that 14-frame yellow window right before the cover.
    let wakeFps = 24.0
    let targetDur = min(3.0, max(1.5, edit.wakeTargetSec))
    let isWakePack = edit.wakeFit == .wake
    let outLength = isWakePack ? targetDur : (edit.wakeFit == .clip && length > targetDur + 0.01 ? targetDur : length)
    let timeScale = isWakePack ? max(1.0, length / (14.0 / wakeFps)) : (outLength > 0 ? length / outLength : 1.0)
    let condensing = isWakePack || timeScale > 1.005
    let totalWakeFrames = max(36, Int((targetDur * wakeFps).rounded()))
    let wakeCoverFrame = max(14, totalWakeFrames - 2)
    let outCover = isWakePack ? (Double(wakeCoverFrame) / wakeFps) : (cover / timeScale)
    let wakeWindow = 14.0 / wakeFps
    let wakeLead = outCover - wakeWindow
    let settling = edit.settle > 0.001
    let sourceFps = schedule == nil ? Double(loaded.nominalFrameRate) : Double(kept.count) / length
    // The videos of a collage have different frame times once repeats are left out, so they meet at 60 fps.
    let meets = !edit.collage.isEmpty && repeatedFrames.contains { !$0.isEmpty }
    let targetFps: Double? = condensing
        ? wakeFps
        : (settling || meets
            ? 60.0
            : (sourceFps < (schedule == nil ? 24.0 : 23.5) ? 30.0 : (sourceFps > 60.5 ? 60.0 : nil)))
    let encodeFps = targetFps ?? sourceFps
    // Filling up a slow video by repeating frames would stutter, so frames in between are mixed.
    let blending = encodeFps > sourceFps + 0.5 || settling || meets || condensing
    let curve = SettleCurve(duration: outLength, cover: outCover, strength: edit.settle, curve: edit.motionCurve)
    var outputTimes = shownTimes
    var coverIndex = (plan == nil ? kept : shownTimes).firstIndex(of: cover) ?? 0
    if isWakePack {
        outputTimes = (0..<totalWakeFrames).map { Double($0) / wakeFps }
        coverIndex = wakeCoverFrame
    } else if let rate = targetFps {
        let before = Int((outCover * rate).rounded())
        let after = max(1, Int(((outLength - outCover) * rate).rounded(.down)))
        outputTimes = (0..<before).map { outCover * Double($0) / Double(before) }
            + (0..<after).map { outCover + (outLength - outCover) * Double($0) / Double(after) }
        coverIndex = before
    }

    let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mov)
    let videoInput = AVAssetWriterInput(mediaType: .video, outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.hevc,
        AVVideoWidthKey: Int(edit.canvas.width),
        AVVideoHeightKey: Int(edit.canvas.height),
        AVVideoColorPropertiesKey: [
            AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
            AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
            AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
        ],
        AVVideoCompressionPropertiesKey: [
            AVVideoAverageBitRateKey: encodedBitRate,
            kVTCompressionPropertyKey_DataRateLimits as String: encodedRateLimit,
            AVVideoExpectedSourceFrameRateKey: max(24, Int(encodeFps.rounded())),
        ],
    ])
    videoInput.expectsMediaDataInRealTime = false
    let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: videoInput, sourcePixelBufferAttributes: [
        kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA),
        kCVPixelBufferWidthKey as String: Int(edit.canvas.width),
        kCVPixelBufferHeightKey as String: Int(edit.canvas.height),
        kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String: Any],
    ])
    guard writer.canAdd(videoInput) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not add the video track")
    }
    writer.add(videoInput)

    var audio: (reader: AVAssetReader, output: AVAssetReaderTrackOutput, input: AVAssetWriterInput)?
    // Sound does not fit a picture that runs backwards or is condensed to 1.5 s.
    if edit.playback == .forward, !condensing, let track = loaded.audioTrack {
        let audioReader = try AVAssetReader(asset: asset)
        audioReader.timeRange = range
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        let input = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: loaded.audioFormatDescriptions.first)
        input.expectsMediaDataInRealTime = false
        if audioReader.canAdd(output), writer.canAdd(input) {
            audioReader.add(output)
            writer.add(input)
            guard audioReader.startReading() else { throw readFailure(audioReader) }
            audio = (audioReader, output, input)
        }
    }

    guard writer.startWriting() else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not start writing the movie")
    }
    writer.startSession(atSourceTime: range.start)

    let screen = CGRect(origin: .zero, size: edit.canvas)
    let context = CIContext(options: [.cacheIntermediates: false])
    let composer = FrameComposer(edit: edit, context: context)
    let panels = edit.collage.isEmpty ? [] : collagePanels(
        count: edit.collage.count + 1, canvas: edit.canvas, columns: edit.collageColumns
    )
    // Each video has its own size and position in its own panel.
    let framings = panels.indices.map { edit.collagePanels.indices.contains($0) ? edit.collagePanels[$0] : PanelFraming() }
    let panelComposers = zip(panels, framings).map { panel, framing in
        FrameComposer(edit: WallpaperEdit(
            zoom: framing.zoom, offsetX: framing.offset_x, offsetY: framing.offset_y,
            blurredBackground: false, settle: 0, canvas: panel.size, staysInside: true
        ), context: context)
    }
    func looping(_ url: URL, _ index: Int, repeated: [Double], turn: Turn) throws -> LoopingSource {
        try LoopingSource(
            url: url, clipLength: length, repeated: repeated, coverSec: framings[index].cover_sec, clipCover: cover,
            panel: panels[index].size, zoom: framings[index].zoom, turn: turn, composer: panelComposers[index]
        )
    }
    // The main video follows the clip, or like the others its own rest frame.
    let mainLoop = framings.first?.cover_sec == nil ? nil : try looping(asset.url, 0, repeated: ownRepeats, turn: edit.turn)
    let source = mainLoop != nil ? nil : try FrameSource(sourceClip(
        asset: asset, loaded: loaded, range: range,
        divider: readDivider(loaded, turn: edit.turn, panel: panels.first?.size ?? edit.canvas, zoom: framings.first?.zoom ?? edit.zoom),
        schedule: schedule, turn: edit.turn, composer: panelComposers.first ?? composer
    ), plan: plan)
    let extras = try edit.collage.enumerated().map { index, url in
        try looping(
            url, index + 1, repeated: repeatedFrames.indices.contains(index + 1) ? repeatedFrames[index + 1] : [],
            turn: framings[index + 1].turn
        )
    }
    defer {
        source?.cancel()
        mainLoop?.cancel()
        extras.forEach { $0.cancel() }
    }
    func mainPicture(at time: Double, blended: Bool) throws -> CIImage {
        try mainLoop?.picture(at: time, blended: blended)
            ?? source!.picture(at: time, blended: blended)
    }

    func picture(at time: Double, blended: Bool) throws -> CIImage {
        guard !panels.isEmpty else { return try mainPicture(at: time, blended: blended) }
        var screenImage = CIImage(color: .black).cropped(to: screen)
        for (index, panel) in panels.enumerated() {
            let image = index == 0
                ? try mainPicture(at: time, blended: blended)
                : try extras[index - 1].picture(at: time, blended: blended)
            screenImage = image
                .transformed(by: CGAffineTransform(translationX: panel.minX, y: panel.minY))
                .composited(over: screenImage)
        }
        return screenImage.cropped(to: screen)
    }

    func appendFrame(_ index: Int) throws {
        let time = outputTimes[index]
        let mapped: Double
        if isWakePack {
            // Strictly monotonic so forward-only AVAssetReader never rewinds and there is zero cut at wakeLead.
            let splitPoint = cover * 0.08
            if time < wakeLead {
                mapped = wakeLead > 0 ? (time / wakeLead) * splitPoint : 0
            } else if time <= outCover {
                let u = max(0, min(1, (time - wakeLead) / wakeWindow))
                mapped = splitPoint + (cover - splitPoint) * (settling ? edit.motionCurve.progress(edit.settle, u) : u)
            } else {
                let tail = max(0.001, outLength - outCover)
                let u = max(0, min(1, (time - outCover) / tail))
                mapped = cover + (length - cover) * (settling ? edit.motionCurve.afterCover.progress(edit.settle, u) : u)
            }
        } else {
            mapped = (settling ? curve.sourceTime(time) : time) * timeScale
        }
        // The cover stays one real frame, never a blend of two.
        let image = try picture(at: mapped, blended: blending && index != coverIndex)
        var buffer: CVPixelBuffer?
        guard let pool = adaptor.pixelBufferPool,
              CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer) == kCVReturnSuccess, let buffer else {
            throw BridgeFailure(code: "write_failed", detail: "Could not create a video frame")
        }
        composer.render(image, into: buffer)
        let presentation = CMTimeAdd(range.start, CMTime(seconds: time, preferredTimescale: 60000))
        guard adaptor.append(buffer, withPresentationTime: presentation) else {
            throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not write a video frame")
        }
    }

    do {
        var nextFrame = 0
        var audioDone = audio == nil
        while nextFrame < outputTimes.count || !audioDone {
            var progressed = false
            if nextFrame < outputTimes.count, videoInput.isReadyForMoreMediaData {
                try autoreleasepool { try appendFrame(nextFrame) }
                nextFrame += 1
                if nextFrame == outputTimes.count { videoInput.markAsFinished() }
                progressed = true
            }
            if !audioDone, let audio, audio.input.isReadyForMoreMediaData {
                if let sample = audio.output.copyNextSampleBuffer() {
                    guard audio.input.append(sample) else {
                        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not write the sound")
                    }
                } else {
                    guard audio.reader.status == .completed else { throw readFailure(audio.reader) }
                    audio.input.markAsFinished()
                    audioDone = true
                }
                progressed = true
            }
            if writer.status == .failed {
                throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not write the movie")
            }
            if !progressed { usleep(1000) }
        }
        try source?.finish()
        // The frame list was read separately and is complete, so the last picture must be in it.
        // With a plan every frame was looked for by its time.
        if let source, plan == nil, !isWakePack {
            let tolerance = max(0.1, timeScale / encodeFps + 0.05)
            guard let lastFrame = frames.last, source.lastRead > lastFrame - tolerance else { throw readFailure(nil) }
        }
    } catch {
        audio?.reader.cancelReading()
        writer.cancelWriting()
        throw error
    }

    writer.endSession(atSourceTime: CMTimeAdd(range.start, CMTime(seconds: outLength, preferredTimescale: 600)))
    let finished = DispatchSemaphore(value: 0)
    writer.finishWriting { finished.signal() }
    finished.wait()
    guard writer.status == .completed else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not finish the movie")
    }
    return EditPayload(video_path: outputURL.path, duration_sec: outLength, keyframe_sec: outputTimes[coverIndex], source_keyframe_sec: sourceCover)
}

@_cdecl("lp_render_wallpaper_edit")
public func lp_render_wallpaper_edit(
    _ videoPathPtr: UnsafePointer<CChar>?,
    _ outputPathPtr: UnsafePointer<CChar>?,
    _ startSec: Double,
    _ durationSec: Double,
    _ keyframeSec: Double,
    _ zoom: Double,
    _ offsetX: Double,
    _ offsetY: Double,
    _ blurredBackground: Bool,
    _ settle: Double,
    _ wakeFitRaw: UInt32,
    _ wakeTargetSec: Double,
    _ motionCurve: UnsafePointer<CChar>?,
    _ playback: UnsafePointer<CChar>?,
    _ quarterTurns: UInt32,
    _ mirrored: Bool,
    _ canvasWidth: UInt32,
    _ canvasHeight: UInt32,
    _ collagePathsJSON: UnsafePointer<CChar>?,
    _ collageColumns: Bool,
    _ collagePanelsJSON: UnsafePointer<CChar>?,
    _ repeatedFramesJSON: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let videoPathPtr, let outputPathPtr,
          let motionCurve, let curve = MotionCurve(rawValue: String(cString: motionCurve)),
          let playback, let direction = Playback(rawValue: String(cString: playback)),
          let collagePathsJSON, let collagePanelsJSON, let repeatedFramesJSON,
          let collage = try? JSONDecoder().decode([String].self, from: Data(String(cString: collagePathsJSON).utf8)),
          let collagePanels = try? JSONDecoder().decode([PanelFraming].self, from: Data(String(cString: collagePanelsJSON).utf8)),
          let repeatedFrames = try? JSONDecoder().decode([[Double]].self, from: Data(String(cString: repeatedFramesJSON).utf8)) else {
        return jsonError("internal", "Invalid argument")
    }
    if let missing = collage.first(where: { !FileManager.default.fileExists(atPath: $0) }) {
        return jsonError("file_missing", missing)
    }
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: videoPathPtr)))
    do {
        return jsonSuccess(try renderEditedMovie(
            asset: asset,
            loaded: try loadAssetMetadata(asset),
            startSec: startSec,
            durationSec: durationSec,
            keyframeSec: keyframeSec,
            edit: WallpaperEdit(
                zoom: zoom,
                offsetX: offsetX,
                offsetY: offsetY,
                blurredBackground: blurredBackground,
                settle: settle,
                wakeFit: WakeFit(rawValue: wakeFitRaw) ?? .off,
                wakeTargetSec: wakeTargetSec,
                motionCurve: curve,
                playback: direction,
                turn: Turn(quarters: Int(quarterTurns), mirrored: mirrored),
                canvas: CGSize(width: Int(canvasWidth), height: Int(canvasHeight)),
                collage: collage.map { URL(fileURLWithPath: $0) },
                collageColumns: collageColumns,
                collagePanels: collagePanels
            ),
            repeatedFrames: repeatedFrames,
            outputURL: URL(fileURLWithPath: String(cString: outputPathPtr))
        ))
    } catch {
        return jsonError(error, fallback: "write_failed")
    }
}

private func writeHighResCoverHeic(
    asset: AVURLAsset,
    timeSec: Double,
    assetIdentifier: String,
    edit: WallpaperEdit?,
    info: StoredInfo,
    outputURL: URL,
    pvtURL: URL
) throws {
    // A little after the start of the frame, so rounding cannot pick the frame before it.
    let insideFrame = CMTime(seconds: max(0, timeSec) + 0.002, preferredTimescale: 90_000)
    if let edit {
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        let srcCG = try generator.copyCGImage(at: insideFrame, actualTime: nil)
        let composer = FrameComposer(edit: edit)
        let composed = composer.compose(edit.turn.apply(CIImage(cgImage: srcCG)))
        let context = CIContext(options: [.cacheIntermediates: false])
        guard let finalCG = context.createCGImage(composed, from: CGRect(origin: .zero, size: edit.canvas)) else {
            throw BridgeFailure(code: "frame_failed", detail: "Could not render high-resolution cover frame")
        }
        let targetType = UTType.heic.identifier as CFString
        guard let dest = CGImageDestinationCreateWithURL(outputURL as CFURL, targetType, 1, nil) else {
            throw BridgeFailure(code: "write_failed", detail: "Could not create the HEIC file")
        }
        CGImageDestinationAddImage(dest, finalCG, coverProperties(assetIdentifier: assetIdentifier, info: info))
        guard CGImageDestinationFinalize(dest) else {
            throw BridgeFailure(code: "write_failed", detail: "Could not write the HEIC file")
        }
    } else {
        try writeHeicKeyFrame(
            asset: asset,
            at: insideFrame,
            assetIdentifier: assetIdentifier,
            info: info,
            outputURL: outputURL
        )
    }

    let fm = FileManager.default
    var isDir: ObjCBool = false
    if fm.fileExists(atPath: pvtURL.path, isDirectory: &isDir), isDir.boolValue {
        let pvtImage = pvtURL.appendingPathComponent(outputURL.lastPathComponent)
        if fm.fileExists(atPath: pvtImage.path) {
            try fm.removeItem(at: pvtImage)
        }
        try fm.copyItem(at: outputURL, to: pvtImage)
    }
}

@_cdecl("lp_write_high_res_cover")
public func lp_write_high_res_cover(
    _ videoPathPtr: UnsafePointer<CChar>?,
    _ timeSec: Double,
    _ assetIdPtr: UnsafePointer<CChar>?,
    _ hasEdit: Bool,
    _ zoom: Double,
    _ offsetX: Double,
    _ offsetY: Double,
    _ blurredBackground: Bool,
    _ quarterTurns: UInt32,
    _ mirrored: Bool,
    _ canvasWidth: UInt32,
    _ canvasHeight: UInt32,
    _ outputImagePathPtr: UnsafePointer<CChar>?,
    _ pvtPathPtr: UnsafePointer<CChar>?,
    _ infoPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let videoPathPtr, let assetIdPtr, let outputImagePathPtr, let pvtPathPtr else {
        return jsonError("internal", "Null argument")
    }
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: videoPathPtr)))
    let edit: WallpaperEdit? = hasEdit ? WallpaperEdit(
        zoom: zoom,
        offsetX: offsetX,
        offsetY: offsetY,
        blurredBackground: blurredBackground,
        settle: 0,
        turn: Turn(quarters: Int(quarterTurns), mirrored: mirrored),
        canvas: CGSize(width: Int(canvasWidth), height: Int(canvasHeight))
    ) : nil
    do {
        try writeHighResCoverHeic(
            asset: asset,
            timeSec: timeSec,
            assetIdentifier: String(cString: assetIdPtr),
            edit: edit,
            info: .decode(infoPtr),
            outputURL: URL(fileURLWithPath: String(cString: outputImagePathPtr)),
            pvtURL: URL(fileURLWithPath: String(cString: pvtPathPtr))
        )
        return jsonSuccess(["ok": true])
    } catch {
        return jsonError(error, fallback: "frame_failed")
    }
}
