import AVFoundation
import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import ImageIO
import UniformTypeIdentifiers

// Renders the user's framing and settling choices into a phone-shaped movie. The normal Live Photo
// conversion then runs on that movie without encoding it again.

struct WallpaperEdit {
    /// 1 fills the screen; smaller shows more of the video.
    let zoom: Double
    /// Movement from the centre, as a share of the screen width and height. Positive is right and down.
    let offsetX: Double
    let offsetY: Double
    let blurredBackground: Bool
    /// 0 keeps the original speed; higher slows down more on the way into the cover frame.
    let settle: Double
    let canvas: CGSize
}

private struct EditPayload: Codable {
    let video_path: String
    let duration_sec: Double
    let keyframe_sec: Double
}

/// Maps output time to source time. Both sides of the cover keep their length, so the cover frame, the
/// total length and the sound stay in place; only the speed inside each side changes.
/// `ui/app.js` (`settleRate`) plays the preview with the same curve.
struct SettleCurve {
    let duration: Double
    let cover: Double
    let strength: Double

    func sourceTime(_ time: Double) -> Double {
        if time <= cover {
            guard cover > 0 else { return 0 }
            let x = max(0, time / cover)
            return cover * ((1 - strength) * x + strength * (1 - (1 - x) * (1 - x)))
        }
        let rest = duration - cover
        guard rest > 0 else { return duration }
        let x = min(1, (time - cover) / rest)
        return cover + rest * ((1 - strength) * x + strength * x * x)
    }
}

private struct SourceFrame {
    let time: Double
    let image: CIImage
}

/// Enough bits that encoding once is not visible: a quarter bit per pixel, more than an iPhone records with.
func highQualityBitRate(_ size: CGSize, framesPerSecond: Double) -> Int {
    let wanted = size.width * size.height * max(24, framesPerSecond) * 0.25
    return Int(min(max(wanted, 24_000_000), 80_000_000))
}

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
    private let context = CIContext(options: [.cacheIntermediates: false])

    init(edit: WallpaperEdit) { self.edit = edit }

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

        let front = placed(
            scale: fill * edit.zoom,
            dx: edit.offsetX * canvas.width,
            dy: edit.offsetY * canvas.height
        )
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

private func renderEditedMovie(
    asset: AVURLAsset,
    loaded: LoadedAssetMetadata,
    startSec: Double,
    durationSec: Double,
    keyframeSec: Double,
    edit: WallpaperEdit,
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
    guard let firstFrame = frames.first else { throw readFailure(nil) }

    // The cover must be one real frame, never a blend of two.
    let wantedCover = max(0, min(keyframeSec - start, length))
    let cover = frames.last { $0 <= wantedCover + 0.001 } ?? firstFrame

    // Without settling or frame-rate adjustment every source frame is used once, at its own time.
    // Settling uses 60 fps; clips outside 24–60 fps are normalized to 30 or 60 fps for the Lock Screen.
    let settling = edit.settle > 0.001
    let sourceFps = Double(loaded.nominalFrameRate)
    let targetFps: Double? = settling
        ? 60.0
        : (sourceFps < 24.0 ? 30.0 : (sourceFps > 60.5 ? 60.0 : nil))
    let encodeFps = targetFps ?? sourceFps
    let curve = SettleCurve(duration: length, cover: cover, strength: edit.settle)
    var outputTimes = frames
    var coverIndex = frames.firstIndex(of: cover) ?? 0
    if let rate = targetFps {
        let before = Int((cover * rate).rounded())
        let after = max(1, Int(((length - cover) * rate).rounded(.down)))
        outputTimes = (0..<before).map { cover * Double($0) / Double(before) }
            + (0..<after).map { cover + (length - cover) * Double($0) / Double(after) }
        coverIndex = before
    }

    let reader = try AVAssetReader(asset: asset)
    reader.timeRange = range
    let isHDR = loaded.videoFormatDescriptions.first.map {
        let transfer = CMFormatDescriptionGetExtension($0, extensionKey: kCMFormatDescriptionExtension_TransferFunction) as? String
        return transfer == (kCVImageBufferTransferFunction_ITU_R_2100_HLG as String)
            || transfer == (kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String)
    } ?? false
    let pixelFormat = isHDR ? kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange : kCVPixelFormatType_32BGRA
    let videoOutput = AVAssetReaderTrackOutput(
        track: loaded.videoTrack,
        outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: Int(pixelFormat)]
    )
    guard reader.canAdd(videoOutput) else { throw readFailure(reader) }
    reader.add(videoOutput)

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
            AVVideoAverageBitRateKey: highQualityBitRate(edit.canvas, framesPerSecond: encodeFps),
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
    if let track = loaded.audioTrack {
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

    guard reader.startReading() else { throw readFailure(reader) }
    guard writer.startWriting() else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not start writing the movie")
    }
    writer.startSession(atSourceTime: range.start)

    let orientation: CGImagePropertyOrientation
    switch ((rotationDegrees(from: loaded.preferredTransform) % 360) + 360) % 360 {
    case 90: orientation = .right
    case 180: orientation = .down
    case 270: orientation = .left
    default: orientation = .up
    }
    var lastRead = range.start
    func readFrame() -> SourceFrame? {
        while let sample = videoOutput.copyNextSampleBuffer() {
            guard let buffer = CMSampleBufferGetImageBuffer(sample) else { continue }
            lastRead = max(lastRead, CMSampleBufferGetPresentationTimeStamp(sample))
            let time = CMTimeSubtract(CMSampleBufferGetPresentationTimeStamp(sample), range.start).seconds
            let image = CIImage(cvPixelBuffer: buffer, options: isHDR ? [.toneMapHDRtoSDR: true] : [.colorSpace: colorSpace(of: buffer)])
            return SourceFrame(time: max(0, time), image: image.oriented(orientation))
        }
        return nil
    }

    let composer = FrameComposer(edit: edit)
    guard var current = readFrame() else { throw readFailure(reader) }
    var upcoming = readFrame()

    func appendFrame(_ index: Int) throws {
        let time = outputTimes[index]
        let sourceTime = settling ? curve.sourceTime(time) : time
        while let next = upcoming, next.time <= sourceTime + 0.001 {
            current = next
            upcoming = readFrame()
        }
        var image = composer.compose(current.image)
        if settling, index != coverIndex, let next = upcoming, next.time > current.time {
            let mix = max(0, min(1, (sourceTime - current.time) / (next.time - current.time)))
            if mix > 0.02 {
                let blend = CIFilter.dissolveTransition()
                blend.inputImage = image
                blend.targetImage = composer.compose(next.image)
                blend.time = Float(mix)
                image = blend.outputImage?.cropped(to: CGRect(origin: .zero, size: edit.canvas)) ?? image
            }
        }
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
        // nil means "finished" or "failed"; only the status tells them apart.
        while upcoming != nil { upcoming = readFrame() }
        guard reader.status == .completed else { throw readFailure(reader) }
        // The frame list was read separately and is complete, so the last picture must be in it.
        guard let lastFrame = frames.last, CMTimeSubtract(lastRead, range.start).seconds > lastFrame - 0.1 else { throw readFailure(reader) }
    } catch {
        reader.cancelReading()
        audio?.reader.cancelReading()
        writer.cancelWriting()
        throw error
    }

    writer.endSession(atSourceTime: range.end)
    let finished = DispatchSemaphore(value: 0)
    writer.finishWriting { finished.signal() }
    finished.wait()
    guard writer.status == .completed else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not finish the movie")
    }
    return EditPayload(video_path: outputURL.path, duration_sec: length, keyframe_sec: outputTimes[coverIndex])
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
    _ canvasWidth: UInt32,
    _ canvasHeight: UInt32
) -> UnsafeMutablePointer<CChar> {
    guard let videoPathPtr, let outputPathPtr else { return jsonError("internal", "Null argument") }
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
                canvas: CGSize(width: Int(canvasWidth), height: Int(canvasHeight))
            ),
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
    outputURL: URL,
    pvtURL: URL
) throws {
    if let edit {
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        let targetTime = CMTime(seconds: max(0.0, timeSec), preferredTimescale: 600)
        var actualTime = CMTime.zero
        let srcCG = try generator.copyCGImage(at: targetTime, actualTime: &actualTime)
        let composer = FrameComposer(edit: edit)
        let composed = composer.compose(CIImage(cgImage: srcCG))
        let context = CIContext(options: [.cacheIntermediates: false])
        guard let finalCG = context.createCGImage(composed, from: CGRect(origin: .zero, size: edit.canvas)) else {
            throw BridgeFailure(code: "frame_failed", detail: "Could not render high-resolution cover frame")
        }
        let targetType = UTType.heic.identifier as CFString
        guard let dest = CGImageDestinationCreateWithURL(outputURL as CFURL, targetType, 1, nil) else {
            throw BridgeFailure(code: "write_failed", detail: "Could not create the HEIC file")
        }
        let properties: [CFString: Any] = [
            kCGImageDestinationLossyCompressionQuality: 1.0,
            kCGImagePropertyMakerAppleDictionary: ["17": assetIdentifier]
        ]
        CGImageDestinationAddImage(dest, finalCG, properties as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            throw BridgeFailure(code: "write_failed", detail: "Could not write the HEIC file")
        }
    } else {
        try writeHeicKeyFrame(
            asset: asset,
            keyframeSec: timeSec,
            assetIdentifier: assetIdentifier,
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
    _ canvasWidth: UInt32,
    _ canvasHeight: UInt32,
    _ outputImagePathPtr: UnsafePointer<CChar>?,
    _ pvtPathPtr: UnsafePointer<CChar>?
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
        canvas: CGSize(width: Int(canvasWidth), height: Int(canvasHeight))
    ) : nil
    do {
        try writeHighResCoverHeic(
            asset: asset,
            timeSec: timeSec,
            assetIdentifier: String(cString: assetIdPtr),
            edit: edit,
            outputURL: URL(fileURLWithPath: String(cString: outputImagePathPtr)),
            pvtURL: URL(fileURLWithPath: String(cString: pvtPathPtr))
        )
        return jsonSuccess(["ok": true])
    } catch {
        return jsonError(error, fallback: "frame_failed")
    }
}
