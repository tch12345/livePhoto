@preconcurrency import AVFoundation
import CoreGraphics
import CoreImage
import CoreImage.CIFilterBuiltins
import CoreMedia
import CoreVideo
import Foundation
import ImageIO
import Photos
import UIKit
import UniformTypeIdentifiers

// MARK: - Result & Protocol

/// Verified output of an on-device Video -> Live Photo Studio conversion.
/// All metrics (`width`, `height`, `durationSec`, `fps`, `frameCount`) are measured by reopening
/// the finalized output `.mov`.
struct StudioCreationResult: Equatable, Sendable {
    let assetId: String
    let title: String
    let photoURL: URL
    let videoURL: URL
    let thumbnailURL: URL?
    let previewJPEGData: Data?
    let mode: String
    let durationSec: Double
    let width: Int
    let height: Int
    let fps: Double
    let frameCount: Int
    /// The motion slows into the cover.
    let smoothMotion: Bool
    /// Measured: the cover marks a real frame of the finished movie.
    let coverOnFrame: Bool
    let wallpaperReady: Bool
    let wallpaperScore: Int
}

/// Contract for on-device video probing, frame preview extraction, and Lock Screen Live Photo creation.
protocol VideoStudioProcessing: Sendable {
    func probeVideo(url: URL) async throws -> StudioVideoMetadata
    func extractFramePreview(url: URL, timeSec: Double, maxSize: Int) async throws -> UIImage
    func createLivePhoto(
        from url: URL,
        title: String,
        startSec: Double,
        durationSec: Double,
        keyframeSec: Double,
        losslessPassthrough: Bool,
        smoothMotion: Bool,
        autoAdjustSize: PixelSize?,
        targetFPS: Double?,
        destinationDir: URL,
        onProgress: @escaping @Sendable (Double, String) -> Void
    ) async throws -> StudioCreationResult
}

// MARK: - Engine Implementation

/// Standalone iOS/iPadOS Video -> Lock Screen Live Photo engine built with AVFoundation, CoreImage,
/// ImageIO, and PhotoKit.
///
/// Guarantees:
/// - Full-resolution cover photo with Apple `MakerApple["17"]` = `assetId`
/// - Lossless H.264/HEVC passthrough whenever possible; single-pass Rec. 709 high-bitrate HEVC
///   encoding when scaling for the Lock Screen (`WallpaperReadiness.lockScreenSize`) or normalizing frame rate
/// - All three Apple Lock Screen metadata entries (`content.identifier`, `still-image-time` +
///   `live-photo-still-image-transform`, per-frame `live-photo-info`)
/// - Reopens and verifies the finalized `.mov` before saving natively via `PHAssetCreationRequest`
struct VideoStudioEngine: VideoStudioProcessing {
    // MARK: 1. Probe Video

    func probeVideo(url: URL) async throws -> StudioVideoMetadata {
        guard FileManager.default.fileExists(atPath: url.path) else {
            throw CompanionError.invalidMedia(L10n.tr("error.videoNotFound"))
        }

        let asset = AVURLAsset(url: url)
        let duration = try await asset.load(.duration)
        let durationSec = CMTimeGetSeconds(duration)
        guard durationSec.isFinite && durationSec > 0.05 else {
            throw CompanionError.invalidMedia(L10n.tr("error.videoTooShort"))
        }

        let videoTracks = try await asset.loadTracks(withMediaType: .video)
        guard let videoTrack = videoTracks.first else {
            throw CompanionError.invalidMedia(L10n.tr("error.noVideoTrack"))
        }
        let audioTracks = (try? await asset.loadTracks(withMediaType: .audio)) ?? []

        let (preferredTransform, naturalSize, nominalFrameRate, formatDescs) = try await videoTrack.load(
            .preferredTransform,
            .naturalSize,
            .nominalFrameRate,
            .formatDescriptions
        )

        let transformed = naturalSize.applying(preferredTransform)
        let width = max(2, Int(abs(transformed.width).rounded()))
        let height = max(2, Int(abs(transformed.height).rounded()))
        let fps = nominalFrameRate > 0 ? Double(nominalFrameRate) : 30.0
        let rot = Self.rotationDegrees(from: preferredTransform)

        var codecName = "unknown"
        var passthroughCompatible = false
        var isHDR = false

        if let desc = formatDescs.first {
            let fourCC = LockScreenMetadata.fourCCString(CMFormatDescriptionGetMediaSubType(desc)).lowercased()
            switch fourCC {
            case "avc1", "avc3":
                codecName = "h264"
                passthroughCompatible = true
            case "hvc1", "hev1":
                codecName = "hevc"
                passthroughCompatible = true
            default:
                codecName = fourCC.isEmpty ? "unknown" : fourCC
                passthroughCompatible = false
            }

            if let extensions = CMFormatDescriptionGetExtensions(desc) as? [String: Any],
               let transfer = extensions[kCVImageBufferTransferFunctionKey as String] as? String {
                if transfer == (kCVImageBufferTransferFunction_ITU_R_2100_HLG as String) ||
                    transfer == (kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String) {
                    isHDR = true
                }
            }
        }

        let attrs = try? FileManager.default.attributesOfItem(atPath: url.path)
        let fileSize = (attrs?[.size] as? NSNumber)?.int64Value ?? 0

        return StudioVideoMetadata(
            url: url,
            fileName: url.lastPathComponent,
            fileSizeBytes: fileSize,
            durationSec: durationSec,
            width: width,
            height: height,
            fps: fps,
            codec: codecName,
            isPassthroughCompatible: passthroughCompatible,
            isHDR: isHDR,
            rotationDegrees: rot,
            hasAudio: !audioTracks.isEmpty
        )
    }

    // MARK: 2. Exact Frame Preview

    func extractFramePreview(url: URL, timeSec: Double, maxSize: Int = 1080) async throws -> UIImage {
        let asset = AVURLAsset(url: url)
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        if maxSize > 0 {
            generator.maximumSize = CGSize(width: CGFloat(maxSize), height: CGFloat(maxSize))
        }
        let targetTime = CMTime(seconds: max(0.0, timeSec), preferredTimescale: 600)
        let cgImage = try await generator.image(at: targetTime).image
        return UIImage(cgImage: cgImage)
    }

    // MARK: 3. Create Lock Screen Live Photo

    func createLivePhoto(
        from url: URL,
        title: String,
        startSec: Double,
        durationSec: Double,
        keyframeSec: Double,
        losslessPassthrough: Bool,
        smoothMotion: Bool,
        autoAdjustSize: PixelSize?,
        targetFPS: Double?,
        destinationDir: URL,
        onProgress: @escaping @Sendable (Double, String) -> Void
    ) async throws -> StudioCreationResult {
        let meta = try await probeVideo(url: url)

        let stagingDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-studio-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: stagingDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: stagingDir) }

        let assetId = UUID().uuidString.uppercased()
        let asset = AVURLAsset(url: url)
        let videoTracks = try await asset.loadTracks(withMediaType: .video)
        guard let videoTrack = videoTracks.first else {
            throw CompanionError.invalidMedia("No video track found")
        }
        let audioTrack = (try? await asset.loadTracks(withMediaType: .audio))?.first

        let sourceClock = try await videoTrack.load(.naturalTimeScale)
        let (preferredTransform, naturalSize, nominalFrameRate, videoFormatDescs, trackTimeRange, trackSegments) = try await videoTrack.load(
            .preferredTransform,
            .naturalSize,
            .nominalFrameRate,
            .formatDescriptions,
            .timeRange,
            .segments
        )
        let trackEnd = trackSegments.last(where: { !$0.isEmpty })?.timeMapping.target.end ?? trackTimeRange.end
        let audioFormatDescs: [CMFormatDescription]
        if let audioTrack {
            audioFormatDescs = (try? await audioTrack.load(.formatDescriptions)) ?? []
        } else {
            audioFormatDescs = []
        }

        let clampedStart = max(0.0, min(startSec, max(0.0, meta.durationSec - 0.1)))
        let clampedDuration = max(0.5, min(durationSec, max(0.5, meta.durationSec - clampedStart)))
        let clampedKeyframe = max(clampedStart, min(keyframeSec, clampedStart + clampedDuration))
        let keyframeOffsetSec = max(0.0, min(clampedKeyframe - clampedStart, clampedDuration))

        // Step 1: Decide lossless passthrough vs single-pass HEVC re-encode.
        // Cutting at a non-zero start time with passthrough copies hidden pre-roll frames from the
        // previous IDR keyframe, which can leave the visible clip with zero keyframes and cause iOS
        // Lock Screen FRC to reject motion. Re-encode cleanly for non-zero starts unless the user
        // explicitly locked lossless passthrough.
        let effectiveResize = losslessPassthrough ? nil : autoAdjustSize
        let effectiveTargetFPS = losslessPassthrough ? nil : targetFPS
        let settling = smoothMotion && !losslessPassthrough
        let needsCleanStartKeyframe = !losslessPassthrough && clampedStart > 0.05
        let usePassthrough = meta.isPassthroughCompatible
            && effectiveResize == nil
            && effectiveTargetFPS == nil
            && !needsCleanStartKeyframe
            && !settling

        let stagedMovURL = stagingDir.appendingPathComponent("paired.mov")
        let timeRange = CMTimeRange(
            start: CMTime(seconds: clampedStart, preferredTimescale: 600),
            duration: CMTime(seconds: clampedDuration, preferredTimescale: 600)
        )

        if usePassthrough {
            onProgress(0.45, L10n.tr("studio.create.remuxing"))
        } else {
            onProgress(0.45, L10n.tr("studio.create.encoding"))
        }

        // Step 2: Write the movie. An encoded one also returns its cover frame in full resolution.
        let (modeString, encodedCover): (String, CGImage?) = try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    if usePassthrough {
                        try Self.writePassthroughPairedMovie(
                            asset: asset,
                            videoTrack: videoTrack,
                            audioTrack: audioTrack,
                            preferredTransform: preferredTransform,
                            naturalSize: naturalSize,
                            nominalFrameRate: nominalFrameRate,
                            sourceClock: sourceClock,
                            trackEnd: trackEnd,
                            videoFormatDesc: videoFormatDescs.first,
                            audioFormatDesc: audioFormatDescs.first,
                            timeRange: timeRange,
                            keyframeOffsetSec: keyframeOffsetSec,
                            assetId: assetId,
                            outputURL: stagedMovURL
                        )
                        continuation.resume(returning: ("passthrough", nil))
                    } else {
                        let enlarged = settling ? SmoothMotion.enlargedSize(width: meta.width, height: meta.height) : nil
                        let outSize = effectiveResize ?? enlarged ?? PixelSize(width: meta.width, height: meta.height)
                        let cover = try Self.writeEncodedPairedMovie(
                            asset: asset,
                            videoTrack: videoTrack,
                            audioTrack: audioTrack,
                            preferredTransform: preferredTransform,
                            nominalFrameRate: nominalFrameRate,
                            trackEnd: trackEnd,
                            isHDR: meta.isHDR,
                            audioFormatDesc: audioFormatDescs.first,
                            timeRange: timeRange,
                            keyframeOffsetSec: keyframeOffsetSec,
                            outputSize: outSize,
                            targetFPS: settling ? SmoothMotion.frameRate : effectiveTargetFPS,
                            settle: settling ? SmoothMotion.strength : 0,
                            assetId: assetId,
                            outputURL: stagedMovURL
                        )
                        continuation.resume(returning: ("hevc", cover))
                    }
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }

        // The cover of an encoded movie comes from the same decoded frame and has the same colours. A cover in
        // the colours of a wide-gamut source looks brighter or darker than the movie, and the iPhone refuses it.
        onProgress(0.70, L10n.tr("studio.create.extractingCover"))
        let stagedCoverURL: URL
        if let encodedCover {
            stagedCoverURL = try ImageEncoder.writeStill(encodedCover, assetId: assetId, outputDir: stagingDir)
        } else {
            stagedCoverURL = try await ImageEncoder.writeVideoFrameStillWithAssetId(
                asset: asset,
                timeSec: clampedKeyframe,
                assetId: assetId,
                outputDir: stagingDir
            )
        }
        let previewJPEGData = ImageEncoder.makePreviewJPEG(from: stagedCoverURL, maxPixelSize: 900)

        // Step 3: Reopen and verify the finalized MOV (all 3 Lock Screen metadata entries + real frame count)
        onProgress(0.76, L10n.tr("studio.create.verifying"))
        let verified = try await Self.verifyPairedMovie(at: stagedMovURL, assetId: assetId)

        // Step 4: Save natively into Photos via PHAssetCreationRequest
        onProgress(0.88, L10n.tr("studio.create.savingPhotos"))
        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            throw CompanionError.photoLibrary(L10n.tr("error.photosAddDenied"))
        }

        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            request.addResource(with: .photo, fileURL: stagedCoverURL, options: nil)
            request.addResource(with: .pairedVideo, fileURL: stagedMovURL, options: nil)
        }

        // Step 5: Persist finished pair to RecentMedia for instant Send-to-Android QR sharing
        onProgress(0.96, L10n.tr("studio.create.caching"))
        try FileManager.default.createDirectory(at: destinationDir, withIntermediateDirectories: true)
        let prefix = "studio-\(UUID().uuidString.lowercased())"
        let coverExt = stagedCoverURL.pathExtension.isEmpty ? "heic" : stagedCoverURL.pathExtension
        let finalPhotoURL = destinationDir.appendingPathComponent("\(prefix).\(coverExt)")
        let finalMovURL = destinationDir.appendingPathComponent("\(prefix).mov")
        try FileManager.default.moveItem(at: stagedCoverURL, to: finalPhotoURL)
        try FileManager.default.moveItem(at: stagedMovURL, to: finalMovURL)

        var finalThumbURL: URL?
        if let previewJPEGData {
            let thumbURL = destinationDir.appendingPathComponent("\(prefix)-thumb.jpg")
            if (try? previewJPEGData.write(to: thumbURL, options: .atomic)) != nil {
                finalThumbURL = thumbURL
            }
        }

        // Compute honest readiness from measured output
        let measuredMeta = StudioVideoMetadata(
            url: finalMovURL,
            fileName: finalMovURL.lastPathComponent,
            fileSizeBytes: 0,
            durationSec: verified.durationSec,
            width: verified.width,
            height: verified.height,
            fps: verified.fps,
            codec: modeString == "passthrough" ? meta.codec : "hevc",
            isPassthroughCompatible: true,
            isHDR: modeString == "passthrough" ? meta.isHDR : false,
            rotationDegrees: 0,
            hasAudio: meta.hasAudio
        )
        let report = WallpaperReadiness.evaluate(
            meta: measuredMeta,
            startSec: 0,
            durationSec: verified.durationSec,
            keyframeSec: min(keyframeOffsetSec, verified.durationSec)
        )

        onProgress(1.0, L10n.tr("studio.create.done"))

        let cleanTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        return StudioCreationResult(
            assetId: assetId,
            title: cleanTitle.isEmpty ? meta.displayTitle : cleanTitle,
            photoURL: finalPhotoURL,
            videoURL: finalMovURL,
            thumbnailURL: finalThumbURL,
            previewJPEGData: previewJPEGData,
            mode: modeString,
            durationSec: verified.durationSec,
            width: verified.width,
            height: verified.height,
            fps: verified.fps,
            frameCount: verified.frameCount,
            smoothMotion: settling,
            coverOnFrame: verified.coverOnFrame,
            wallpaperReady: report.ready && verified.coverOnFrame
                && (settling || SmoothMotion.enlargedSize(width: verified.width, height: verified.height) == nil),
            wallpaperScore: report.score
        )
    }

    // MARK: - Passthrough Remux Path

    private final class PassthroughStateBox: @unchecked Sendable {
        var framesAppended = 0
        var lastVideoEnd: CMTime = .zero
        var writeError: Error?
        var videoDone = false
        var audioDone = false
        var infoDone = false
        var nextFrameIdx = 0
    }

    private static func writePassthroughPairedMovie(
        asset: AVURLAsset,
        videoTrack: AVAssetTrack,
        audioTrack: AVAssetTrack?,
        preferredTransform: CGAffineTransform,
        naturalSize: CGSize,
        nominalFrameRate: Float,
        sourceClock: CMTimeScale,
        trackEnd: CMTime,
        videoFormatDesc: CMFormatDescription?,
        audioFormatDesc: CMFormatDescription?,
        timeRange: CMTimeRange,
        keyframeOffsetSec: Double,
        assetId: String,
        outputURL: URL
    ) throws {
        if FileManager.default.fileExists(atPath: outputURL.path) {
            try FileManager.default.removeItem(at: outputURL)
        }

        let frames = try collectVerifiedFrameTimes(
            of: videoTrack,
            in: asset,
            timeRange: timeRange,
            trackEnd: trackEnd,
            nominalFrameRate: nominalFrameRate
        )
        guard !frames.isEmpty else {
            throw CompanionError.exportFailed(L10n.tr("error.noVideoFrames"))
        }

        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = timeRange

        let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mov)
        writer.metadata = [LockScreenMetadata.makeContentIdentifierItem(assetId: assetId)]

        let videoReaderOutput = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: nil)
        videoReaderOutput.alwaysCopiesSampleData = false
        guard reader.canAdd(videoReaderOutput) else {
            throw CompanionError.exportFailed("Could not read video track")
        }
        reader.add(videoReaderOutput)

        let videoWriterInput = AVAssetWriterInput(
            mediaType: .video,
            outputSettings: nil,
            sourceFormatHint: videoFormatDesc
        )
        videoWriterInput.expectsMediaDataInRealTime = false
        // 600 units a second cannot hold 29.97 fps exactly; a frame and its entry were then rounded apart.
        videoWriterInput.mediaTimeScale = max(600, sourceClock)
        videoWriterInput.transform = preferredTransform
        guard writer.canAdd(videoWriterInput) else {
            throw CompanionError.exportFailed("Could not add video track")
        }
        writer.add(videoWriterInput)

        var audioReaderOutput: AVAssetReaderTrackOutput?
        var audioWriterInput: AVAssetWriterInput?
        if let audioTrack {
            let aOut = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: nil)
            aOut.alwaysCopiesSampleData = false
            let aIn = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: audioFormatDesc)
            aIn.expectsMediaDataInRealTime = false
            if reader.canAdd(aOut) && writer.canAdd(aIn) {
                reader.add(aOut)
                writer.add(aIn)
                audioReaderOutput = aOut
                audioWriterInput = aIn
            }
        }

        // Per-frame live-photo-info track
        let infoFormat = try LockScreenMetadata.createLivePhotoInfoFormat(frameSize: naturalSize)
        let infoWriterInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: infoFormat)
        infoWriterInput.expectsMediaDataInRealTime = false
        infoWriterInput.mediaTimeScale = max(600, sourceClock)
        let infoAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: infoWriterInput)
        guard writer.canAdd(infoWriterInput) else {
            throw CompanionError.exportFailed("Could not add live-photo-info track")
        }
        writer.add(infoWriterInput)

        // still-image-time + live-photo-still-image-transform track
        let metaFormat = try LockScreenMetadata.createMetadataFormat([
            (LockScreenMetadata.stillImageTimeIdentifier, kCMMetadataBaseDataType_SInt8 as String),
            (LockScreenMetadata.stillImageTransformIdentifier, kCMMetadataBaseDataType_PerspectiveTransformF64 as String),
        ])
        let metaWriterInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: metaFormat)
        metaWriterInput.expectsMediaDataInRealTime = false
        let metaAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: metaWriterInput)
        guard writer.canAdd(metaWriterInput) else {
            throw CompanionError.exportFailed("Could not add still-image-time metadata track")
        }
        writer.add(metaWriterInput)

        guard reader.startReading() else {
            throw reader.error ?? CompanionError.exportFailed("Could not start reading source video")
        }
        guard writer.startWriting() else {
            throw writer.error ?? CompanionError.exportFailed("Could not start writing MOV")
        }
        writer.startSession(atSourceTime: timeRange.start)

        let stillItems = [
            LockScreenMetadata.makeMetadataItem(
                LockScreenMetadata.stillImageTimeIdentifier,
                dataType: kCMMetadataBaseDataType_SInt8 as String,
                value: -1 as NSNumber
            ),
            LockScreenMetadata.makeMetadataItem(
                LockScreenMetadata.stillImageTransformIdentifier,
                dataType: kCMMetadataBaseDataType_PerspectiveTransformF64 as String,
                value: [1, 0, 0, 0, 1, 0, 0, 0, 1] as NSArray
            ),
        ]
        let maxStillStart = CMTimeSubtract(timeRange.end, CMTime(value: 2, timescale: 600))
        let rawStillStart = CMTimeAdd(timeRange.start, CMTime(seconds: keyframeOffsetSec, preferredTimescale: 600))
        // Snap `stillStart` to the exact CMTime of a real video frame so `CMTimeRangeContainsTime`
        // inside iOS VCPSettlingEffectAnalyzer never misses the cover frame due to float rounding.
        let tolerance = CMTime(value: 1, timescale: 1000)
        let snappedStillStart = frames.last(where: { CMTimeCompare($0.start, CMTimeAdd(rawStillStart, tolerance)) <= 0 })?.start
            ?? frames.first?.start
            ?? timeRange.start
        let stillStart = min(max(snappedStillStart, timeRange.start), max(timeRange.start, maxStillStart))
        // The movie clock has 600 ticks a second. Rounded up, the entry would start after the cover frame.
        let stillTick = CMTimeConvertScale(stillStart, timescale: 600, method: .roundTowardZero)
        let stillRange = CMTimeRange(start: stillTick, duration: CMTime(value: 1, timescale: 600))
        guard metaAdaptor.append(AVTimedMetadataGroup(items: stillItems, timeRange: stillRange)) else {
            throw writer.error ?? CompanionError.exportFailed("Could not write still-image-time metadata")
        }
        metaWriterInput.markAsFinished()

        let state = PassthroughStateBox()
        state.lastVideoEnd = timeRange.start
        let group = DispatchGroup()
        let queue = DispatchQueue(label: "com.livephotostudio.ios.studio.passthrough", qos: .userInitiated)
        let incompleteError = CompanionError.exportFailed("Video stream ended unexpectedly")

        group.enter()
        videoWriterInput.requestMediaDataWhenReady(on: queue) {
            while videoWriterInput.isReadyForMoreMediaData {
                if state.videoDone { return }
                if let sample = videoReaderOutput.copyNextSampleBuffer() {
                    let pts = CMSampleBufferGetOutputPresentationTimeStamp(sample)
                    let dur = CMSampleBufferGetOutputDuration(sample)
                    if pts.isValid && pts.isNumeric {
                        let sampleEnd = (dur.isValid && dur.isNumeric && dur.seconds > 0) ? CMTimeAdd(pts, dur) : pts
                        if CMTimeCompare(sampleEnd, state.lastVideoEnd) > 0 {
                            state.lastVideoEnd = sampleEnd
                        }
                    }
                    if !videoWriterInput.append(sample) {
                        state.writeError = writer.error ?? incompleteError
                        state.videoDone = true
                        videoWriterInput.markAsFinished()
                        group.leave()
                        return
                    }
                    state.framesAppended += CMSampleBufferGetNumSamples(sample)
                } else {
                    state.videoDone = true
                    videoWriterInput.markAsFinished()
                    group.leave()
                    return
                }
            }
        }

        group.enter()
        infoWriterInput.requestMediaDataWhenReady(on: queue) {
            while infoWriterInput.isReadyForMoreMediaData {
                if state.infoDone { return }
                guard state.nextFrameIdx < frames.count else {
                    state.infoDone = true
                    infoWriterInput.markAsFinished()
                    group.leave()
                    return
                }
                let frame = frames[state.nextFrameIdx]
                state.nextFrameIdx += 1
                let sec = CMTimeSubtract(frame.start, timeRange.start).seconds
                let entry = LockScreenMetadata.livePhotoInfoEntry(secondsIntoClip: sec)
                let item = LockScreenMetadata.makeMetadataItem(
                    LockScreenMetadata.livePhotoInfoIdentifier,
                    dataType: LockScreenMetadata.livePhotoInfoDataType,
                    value: entry as NSData
                )
                if !infoAdaptor.append(AVTimedMetadataGroup(items: [item], timeRange: frame)) {
                    state.writeError = writer.error ?? incompleteError
                    state.infoDone = true
                    infoWriterInput.markAsFinished()
                    group.leave()
                    return
                }
            }
        }

        if let aOut = audioReaderOutput, let aIn = audioWriterInput {
            group.enter()
            aIn.requestMediaDataWhenReady(on: queue) {
                while aIn.isReadyForMoreMediaData {
                    if state.audioDone { return }
                    if let sample = aOut.copyNextSampleBuffer() {
                        if !aIn.append(sample) {
                            state.writeError = writer.error ?? incompleteError
                            state.audioDone = true
                            aIn.markAsFinished()
                            group.leave()
                            return
                        }
                    } else {
                        state.audioDone = true
                        aIn.markAsFinished()
                        group.leave()
                        return
                    }
                }
            }
        }

        while group.wait(timeout: .now() + 0.25) == .timedOut {
            if writer.status == .failed || reader.status == .failed {
                break
            }
        }

        if let err = state.writeError {
            reader.cancelReading()
            writer.cancelWriting()
            throw err
        }
        guard reader.status == .completed else {
            writer.cancelWriting()
            throw reader.error ?? CompanionError.exportFailed("Source video could not be read completely")
        }
        try requireFrames(upTo: state.lastVideoEnd, trackEnd: trackEnd, nominalFrameRate: nominalFrameRate, in: timeRange)
        guard state.framesAppended > 0 else {
            writer.cancelWriting()
            throw CompanionError.exportFailed("No video frames written")
        }

        let finishSem = DispatchSemaphore(value: 0)
        writer.finishWriting { finishSem.signal() }
        finishSem.wait()

        guard writer.status == .completed else {
            throw writer.error ?? CompanionError.exportFailed("Writer failed to finalize MOV")
        }
    }

    // MARK: - Single-Pass HEVC Re-encode Path (Size / FPS Auto-Fit)

    private struct DecodedFrame {
        let timeSec: Double
        let image: CIImage
    }

    private static let rec709ColorSpace: CGColorSpace = {
        let tags: [CFString: Any] = [
            kCVImageBufferColorPrimariesKey: kCVImageBufferColorPrimaries_ITU_R_709_2,
            kCVImageBufferTransferFunctionKey: kCVImageBufferTransferFunction_ITU_R_709_2,
            kCVImageBufferYCbCrMatrixKey: kCVImageBufferYCbCrMatrix_ITU_R_709_2,
        ]
        return CVImageBufferCreateColorSpaceFromAttachments(tags as CFDictionary)?.takeRetainedValue()
            ?? CGColorSpace(name: CGColorSpace.itur_709)!
    }()

    private static func bufferColorSpace(_ buffer: CVPixelBuffer) -> CGColorSpace {
        guard CVBufferHasAttachment(buffer, kCVImageBufferTransferFunctionKey),
              let tags = CVBufferCopyAttachments(buffer, .shouldPropagate),
              let space = CVImageBufferCreateColorSpaceFromAttachments(tags)?.takeRetainedValue() else {
            return rec709ColorSpace
        }
        return space
    }

    private static func highQualityBitRate(size: PixelSize, fps: Double) -> Int {
        let wanted = Double(size.width * size.height) * max(24.0, fps) * 0.22
        return Int(min(max(wanted, 14_000_000.0), 45_000_000.0))
    }

    private static func writeEncodedPairedMovie(
        asset: AVURLAsset,
        videoTrack: AVAssetTrack,
        audioTrack: AVAssetTrack?,
        preferredTransform: CGAffineTransform,
        nominalFrameRate: Float,
        trackEnd: CMTime,
        isHDR: Bool,
        audioFormatDesc: CMFormatDescription?,
        timeRange: CMTimeRange,
        keyframeOffsetSec: Double,
        outputSize: PixelSize,
        targetFPS: Double?,
        settle: Double,
        assetId: String,
        outputURL: URL
    ) throws -> CGImage {
        if FileManager.default.fileExists(atPath: outputURL.path) {
            try FileManager.default.removeItem(at: outputURL)
        }

        let sourceFrames = try collectVerifiedFrameTimes(
            of: videoTrack,
            in: asset,
            timeRange: timeRange,
            trackEnd: trackEnd,
            nominalFrameRate: nominalFrameRate
        )
        let sourceOffsets = sourceFrames.map { max(0.0, CMTimeSubtract($0.start, timeRange.start).seconds) }
        guard let firstOffset = sourceOffsets.first else {
            throw CompanionError.exportFailed(L10n.tr("error.noVideoFrames"))
        }

        let clipLength = max(0.5, timeRange.duration.seconds)
        let sourceFPS = nominalFrameRate > 0 ? Double(nominalFrameRate) : 30.0
        let encodeFPS = targetFPS ?? sourceFPS

        let wantedCover = max(0.0, min(keyframeOffsetSec, clipLength))
        let coverOffset = sourceOffsets.last(where: { $0 <= wantedCover + 0.001 }) ?? firstOffset

        let settling = settle > 0.001
        let curve = SettleCurve(duration: clipLength, cover: coverOffset, strength: settle)

        let outputOffsets: [Double]
        if let rate = targetFPS {
            let before = Int((coverOffset * rate).rounded())
            let after = max(1, Int(((clipLength - coverOffset) * rate).rounded(.down)))
            let preTimes = before > 0 ? (0..<before).map { coverOffset * Double($0) / Double(before) } : []
            let postTimes = (0..<after).map { coverOffset + (clipLength - coverOffset) * Double($0) / Double(after) }
            outputOffsets = preTimes + postTimes
        } else {
            outputOffsets = sourceOffsets
        }
        guard !outputOffsets.isEmpty else {
            throw CompanionError.exportFailed("No output frames computed")
        }

        // The movie counts 600 units a second. Every time is rounded to that clock here, so a frame, its
        // live-photo-info entry and the cover agree exactly. A difference of 1/60000 s was refused by iOS.
        func movieTime(_ offset: Double) -> CMTime {
            CMTimeAdd(timeRange.start, CMTime(value: CMTimeValue((offset * 600).rounded()), timescale: 600))
        }

        let outputFrameRanges: [CMTimeRange] = outputOffsets.enumerated().compactMap { idx, relSec in
            let start = movieTime(relSec)
            let endSec = idx + 1 < outputOffsets.count ? outputOffsets[idx + 1] : clipLength
            let end = movieTime(max(relSec + 1.0 / 600, endSec))
            return end > start ? CMTimeRange(start: start, end: end) : nil
        }

        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = timeRange
        let pixelFormat = isHDR ? kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange : kCVPixelFormatType_32BGRA
        let videoReaderOutput = AVAssetReaderTrackOutput(
            track: videoTrack,
            outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: Int(pixelFormat)]
        )
        guard reader.canAdd(videoReaderOutput) else {
            throw CompanionError.exportFailed("Could not configure video decoder")
        }
        reader.add(videoReaderOutput)

        let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mov)
        writer.metadata = [LockScreenMetadata.makeContentIdentifierItem(assetId: assetId)]

        let videoInput = AVAssetWriterInput(
            mediaType: .video,
            outputSettings: [
                AVVideoCodecKey: AVVideoCodecType.hevc,
                AVVideoWidthKey: outputSize.width,
                AVVideoHeightKey: outputSize.height,
                AVVideoColorPropertiesKey: [
                    AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
                    AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
                    AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
                ],
                AVVideoCompressionPropertiesKey: [
                    AVVideoAverageBitRateKey: highQualityBitRate(size: outputSize, fps: encodeFPS),
                    AVVideoExpectedSourceFrameRateKey: max(24, Int(encodeFPS.rounded())),
                ],
            ]
        )
        videoInput.expectsMediaDataInRealTime = false
        let pixelAdaptor = AVAssetWriterInputPixelBufferAdaptor(
            assetWriterInput: videoInput,
            sourcePixelBufferAttributes: [
                kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA),
                kCVPixelBufferWidthKey as String: outputSize.width,
                kCVPixelBufferHeightKey as String: outputSize.height,
                kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String: Any],
            ]
        )
        guard writer.canAdd(videoInput) else {
            throw CompanionError.exportFailed("Could not add HEVC video writer")
        }
        writer.add(videoInput)

        // Optional audio passthrough in separate reader so video & audio never block each other
        var audioPipe: (reader: AVAssetReader, output: AVAssetReaderTrackOutput, input: AVAssetWriterInput)?
        if let audioTrack {
            let aReader = try AVAssetReader(asset: asset)
            aReader.timeRange = timeRange
            let aOut = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: nil)
            let aIn = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: audioFormatDesc)
            aIn.expectsMediaDataInRealTime = false
            if aReader.canAdd(aOut) && writer.canAdd(aIn) {
                aReader.add(aOut)
                writer.add(aIn)
                if aReader.startReading() {
                    audioPipe = (aReader, aOut, aIn)
                }
            }
        }

        // Per-frame live-photo-info track matching outputSize
        let infoFormat = try LockScreenMetadata.createLivePhotoInfoFormat(frameSize: outputSize.cgSize)
        let infoInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: infoFormat)
        infoInput.expectsMediaDataInRealTime = false
        let infoAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: infoInput)
        guard writer.canAdd(infoInput) else {
            throw CompanionError.exportFailed("Could not add live-photo-info track")
        }
        writer.add(infoInput)

        // still-image-time + live-photo-still-image-transform track
        let metaFormat = try LockScreenMetadata.createMetadataFormat([
            (LockScreenMetadata.stillImageTimeIdentifier, kCMMetadataBaseDataType_SInt8 as String),
            (LockScreenMetadata.stillImageTransformIdentifier, kCMMetadataBaseDataType_PerspectiveTransformF64 as String),
        ])
        let metaInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: metaFormat)
        metaInput.expectsMediaDataInRealTime = false
        let metaAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: metaInput)
        guard writer.canAdd(metaInput) else {
            throw CompanionError.exportFailed("Could not add still-image-time metadata track")
        }
        writer.add(metaInput)

        guard reader.startReading() else {
            throw reader.error ?? CompanionError.exportFailed("Could not start decoding source video")
        }
        guard writer.startWriting() else {
            throw writer.error ?? CompanionError.exportFailed("Could not start writing HEVC MOV")
        }
        writer.startSession(atSourceTime: timeRange.start)

        // Write still-image-time metadata
        let stillItems = [
            LockScreenMetadata.makeMetadataItem(
                LockScreenMetadata.stillImageTimeIdentifier,
                dataType: kCMMetadataBaseDataType_SInt8 as String,
                value: -1 as NSNumber
            ),
            LockScreenMetadata.makeMetadataItem(
                LockScreenMetadata.stillImageTransformIdentifier,
                dataType: kCMMetadataBaseDataType_PerspectiveTransformF64 as String,
                value: [1, 0, 0, 0, 1, 0, 0, 0, 1] as NSArray
            ),
        ]
        let maxStillStart = CMTimeSubtract(timeRange.end, CMTime(value: 2, timescale: 600))
        let rawStillStart = movieTime(coverOffset)
        let tolerance = CMTime(value: 1, timescale: 1000)
        let snappedStillStart = outputFrameRanges.last(where: { CMTimeCompare($0.start, CMTimeAdd(rawStillStart, tolerance)) <= 0 })?.start
            ?? outputFrameRanges.first?.start
            ?? timeRange.start
        let stillStart = min(max(snappedStillStart, timeRange.start), max(timeRange.start, maxStillStart))
        // The movie clock has 600 ticks a second. Rounded up, the entry would start after the cover frame.
        let stillTick = CMTimeConvertScale(stillStart, timescale: 600, method: .roundTowardZero)
        let stillRange = CMTimeRange(start: stillTick, duration: CMTime(value: 1, timescale: 600))
        guard metaAdaptor.append(AVTimedMetadataGroup(items: stillItems, timeRange: stillRange)) else {
            throw writer.error ?? CompanionError.exportFailed("Could not write still-image-time metadata")
        }
        metaInput.markAsFinished()

        let orientation: CGImagePropertyOrientation
        switch ((rotationDegrees(from: preferredTransform) % 360) + 360) % 360 {
        case 90: orientation = .right
        case 180: orientation = .down
        case 270: orientation = .left
        default: orientation = .up
        }

        let ciContext = CIContext(options: [.cacheIntermediates: false])
        let canvasRect = CGRect(origin: .zero, size: outputSize.cgSize)

        var lastReadPTS = timeRange.start
        func readNextFrame() -> DecodedFrame? {
            while let sample = videoReaderOutput.copyNextSampleBuffer() {
                guard let pixelBuffer = CMSampleBufferGetImageBuffer(sample) else { continue }
                let pts = CMSampleBufferGetOutputPresentationTimeStamp(sample)
                if pts.isNumeric {
                    lastReadPTS = max(lastReadPTS, pts)
                }
                let relSec = max(0.0, CMTimeSubtract(pts, timeRange.start).seconds)
                let options: [CIImageOption: Any] = isHDR
                    ? [.toneMapHDRtoSDR: true]
                    : [.colorSpace: bufferColorSpace(pixelBuffer)]
                let ciImage = CIImage(cvPixelBuffer: pixelBuffer, options: options).oriented(orientation)
                return DecodedFrame(timeSec: relSec, image: ciImage)
            }
            return nil
        }

        func scaledToCanvas(_ image: CIImage) -> CIImage {
            let extent = image.extent
            let sx = canvasRect.width / max(1, extent.width)
            let sy = canvasRect.height / max(1, extent.height)
            return image
                .transformed(by: CGAffineTransform(translationX: -extent.minX, y: -extent.minY))
                .transformed(by: CGAffineTransform(scaleX: sx, y: sy), highQualityDownsample: true)
                .clampedToExtent()
                .cropped(to: canvasRect)
        }

        guard var currentFrame = readNextFrame() else {
            reader.cancelReading()
            writer.cancelWriting()
            throw reader.error ?? CompanionError.exportFailed("Could not decode first frame")
        }
        var upcomingFrame = readNextFrame()

        let coverIdx = outputOffsets.lastIndex(where: { $0 <= coverOffset + 0.0005 }) ?? 0
        var coverImage: CGImage?
        var nextVideoIdx = 0
        var nextInfoIdx = 0
        var audioDone = (audioPipe == nil)

        while nextVideoIdx < outputOffsets.count || nextInfoIdx < outputFrameRanges.count || !audioDone {
            var progressed = false

            if nextVideoIdx < outputOffsets.count && videoInput.isReadyForMoreMediaData {
                try autoreleasepool {
                    let targetSec = outputOffsets[nextVideoIdx]
                    let sourceSec = settling ? curve.sourceTime(targetSec) : targetSec
                    while let next = upcomingFrame, next.timeSec <= sourceSec + 0.001 {
                        currentFrame = next
                        upcomingFrame = readNextFrame()
                    }
                    if nextVideoIdx == coverIdx {
                        let full = currentFrame.image
                        coverImage = ciContext.createCGImage(
                            full, from: full.extent, format: .RGBA8, colorSpace: rec709ColorSpace
                        )
                    }
                    var picture = scaledToCanvas(currentFrame.image)
                    // Slow parts mix neighbouring frames; repeating one would stutter. The cover stays one real frame.
                    if settling, let next = upcomingFrame, next.timeSec > currentFrame.timeSec {
                        let mix = min(1, (sourceSec - currentFrame.timeSec) / (next.timeSec - currentFrame.timeSec))
                        if mix > 0.02 {
                            let blend = CIFilter.dissolveTransition()
                            blend.inputImage = picture
                            blend.targetImage = scaledToCanvas(next.image)
                            blend.time = Float(mix)
                            picture = blend.outputImage?.cropped(to: canvasRect) ?? picture
                        }
                    }

                    var outBuffer: CVPixelBuffer?
                    guard let pool = pixelAdaptor.pixelBufferPool,
                          CVPixelBufferPoolCreatePixelBuffer(nil, pool, &outBuffer) == kCVReturnSuccess,
                          let buffer = outBuffer else {
                        throw CompanionError.exportFailed("Could not allocate output pixel buffer")
                    }
                    CVBufferSetAttachment(buffer, kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2, .shouldPropagate)
                    CVBufferSetAttachment(buffer, kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2, .shouldPropagate)
                    CVBufferSetAttachment(buffer, kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2, .shouldPropagate)
                    ciContext.render(picture, to: buffer, bounds: canvasRect, colorSpace: rec709ColorSpace)

                    let presentation = movieTime(targetSec)
                    guard pixelAdaptor.append(buffer, withPresentationTime: presentation) else {
                        throw writer.error ?? CompanionError.exportFailed("Could not append encoded video frame")
                    }
                }
                nextVideoIdx += 1
                if nextVideoIdx == outputOffsets.count {
                    videoInput.markAsFinished()
                }
                progressed = true
            }

            if nextInfoIdx < outputFrameRanges.count && infoInput.isReadyForMoreMediaData {
                let frameRange = outputFrameRanges[nextInfoIdx]
                nextInfoIdx += 1
                let sec = max(0.0, CMTimeSubtract(frameRange.start, timeRange.start).seconds)
                let entry = LockScreenMetadata.livePhotoInfoEntry(secondsIntoClip: sec)
                let item = LockScreenMetadata.makeMetadataItem(
                    LockScreenMetadata.livePhotoInfoIdentifier,
                    dataType: LockScreenMetadata.livePhotoInfoDataType,
                    value: entry as NSData
                )
                guard infoAdaptor.append(AVTimedMetadataGroup(items: [item], timeRange: frameRange)) else {
                    throw writer.error ?? CompanionError.exportFailed("Could not write live-photo-info frame")
                }
                if nextInfoIdx == outputFrameRanges.count {
                    infoInput.markAsFinished()
                }
                progressed = true
            }

            if !audioDone, let pipe = audioPipe, pipe.input.isReadyForMoreMediaData {
                if let sample = pipe.output.copyNextSampleBuffer() {
                    guard pipe.input.append(sample) else {
                        throw writer.error ?? CompanionError.exportFailed("Could not append audio sample")
                    }
                } else {
                    if pipe.reader.status == .failed {
                        throw pipe.reader.error ?? CompanionError.exportFailed("Audio reader failed")
                    }
                    pipe.input.markAsFinished()
                    audioDone = true
                }
                progressed = true
            }

            if writer.status == .failed {
                reader.cancelReading()
                audioPipe?.reader.cancelReading()
                throw writer.error ?? CompanionError.exportFailed("Writer failed during HEVC encode")
            }

            if !progressed {
                Thread.sleep(forTimeInterval: 0.005)
            }
        }

        // Drain any remaining decoded frames to ensure reader reaches `.completed` without error
        while videoReaderOutput.copyNextSampleBuffer() != nil {}
        if reader.status == .failed {
            writer.cancelWriting()
            throw reader.error ?? CompanionError.exportFailed("Source video reader failed")
        }

        let finishSem = DispatchSemaphore(value: 0)
        writer.finishWriting { finishSem.signal() }
        finishSem.wait()

        guard writer.status == .completed else {
            throw writer.error ?? CompanionError.exportFailed("Writer failed to finalize HEVC MOV")
        }
        guard let coverImage else {
            throw CompanionError.exportFailed("Could not render the cover frame")
        }
        return coverImage
    }

    // MARK: - Frame Verification & Post-Write Measurement

    private struct VerifiedMovieMetrics: Sendable {
        let durationSec: Double
        let width: Int
        let height: Int
        let fps: Double
        let frameCount: Int
        let coverOnFrame: Bool
    }

    /// Reopens the finalized `.mov`, verifies all 3 Lock Screen metadata entries & matching asset ID,
    /// and measures the real frame count, duration, display size, and frame rate.
    private static func verifyPairedMovie(at url: URL, assetId: String) async throws -> VerifiedMovieMetrics {
        let movie = AVURLAsset(url: url)

        let topMetadata = try await movie.load(.metadata)
        let idItems = AVMetadataItem.metadataItems(
            from: topMetadata,
            filteredByIdentifier: .quickTimeMetadataContentIdentifier
        )
        let readId = try await idItems.first?.load(.stringValue)
        guard readId == assetId else {
            throw CompanionError.writeFailed(L10n.tr("error.missingContentIdentifier"))
        }

        var describedIdentifiers = Set<String>()
        let metaTracks = try await movie.loadTracks(withMediaType: .metadata)
        for track in metaTracks {
            let formats = try await track.load(.formatDescriptions)
            for format in formats {
                if let ids = CMMetadataFormatDescriptionGetIdentifiers(format) as? [String] {
                    describedIdentifiers.formUnion(ids)
                }
            }
        }
        for required in [
            LockScreenMetadata.stillImageTimeIdentifier,
            LockScreenMetadata.stillImageTransformIdentifier,
            LockScreenMetadata.livePhotoInfoIdentifier,
        ] where !describedIdentifiers.contains(required) {
            throw CompanionError.writeFailed(L10n.tr("error.missingLockScreenMetadata", required))
        }

        let duration = try await movie.load(.duration)
        let durationSec = max(0.0, CMTimeGetSeconds(duration))
        let videoTracks = try await movie.loadTracks(withMediaType: .video)
        guard let videoTrack = videoTracks.first else {
            throw CompanionError.writeFailed(L10n.tr("error.outputNoVideoTrack"))
        }
        let (transform, naturalSize, nominalFps) = try await videoTrack.load(
            .preferredTransform,
            .naturalSize,
            .nominalFrameRate
        )
        let displaySize = naturalSize.applying(transform)
        let width = max(2, Int(abs(displaySize.width).rounded()))
        let height = max(2, Int(abs(displaySize.height).rounded()))
        let fps = nominalFps > 0 ? Double(nominalFps) : 30.0

        // Count real video frames by reading the finalized file
        // The still-image-time entry must cover the exact time of a frame.
        var stillStart: CMTime?
        for track in metaTracks {
            let formats = try await track.load(.formatDescriptions)
            let ids = formats.flatMap { CMMetadataFormatDescriptionGetIdentifiers($0) as? [String] ?? [] }
            guard ids.contains(LockScreenMetadata.stillImageTimeIdentifier) else { continue }
            stillStart = try await track.load(.segments).first { !$0.isEmpty }?.timeMapping.target.start
        }
        let stillRange = CMTimeRange(start: stillStart ?? .invalid, duration: CMTime(value: 1, timescale: 600))

        let (frameCount, coverOnFrame) = try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<(Int, Bool), Error>) in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let reader = try AVAssetReader(asset: movie)
                    let output = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: nil)
                    output.alwaysCopiesSampleData = false
                    guard reader.canAdd(output) else {
                        throw CompanionError.writeFailed("Could not reopen output video track")
                    }
                    reader.add(output)
                    guard reader.startReading() else {
                        throw reader.error ?? CompanionError.writeFailed("Could not verify output video")
                    }
                    var count = 0
                    var onFrame = false
                    while let sample = output.copyNextSampleBuffer() {
                        count += CMSampleBufferGetNumSamples(sample)
                        onFrame = onFrame || CMTimeRangeContainsTime(
                            stillRange, time: CMSampleBufferGetOutputPresentationTimeStamp(sample)
                        )
                    }
                    guard reader.status == .completed, count > 0 else {
                        throw CompanionError.writeFailed(L10n.tr("error.outputBadFrameCount", count))
                    }
                    continuation.resume(returning: (count, onFrame))
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }

        return VerifiedMovieMetrics(
            durationSec: durationSec.isFinite ? durationSec : 0.0,
            width: width,
            height: height,
            fps: fps,
            frameCount: frameCount,
            coverOnFrame: coverOnFrame
        )
    }

    private static func collectVerifiedFrameTimes(
        of track: AVAssetTrack,
        in asset: AVURLAsset,
        timeRange: CMTimeRange,
        trackEnd: CMTime,
        nominalFrameRate: Float
    ) throws -> [CMTimeRange] {
        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = timeRange
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else {
            throw CompanionError.exportFailed("Could not read video track for timing")
        }
        reader.add(output)
        guard reader.startReading() else {
            throw reader.error ?? CompanionError.exportFailed("Could not start frame timing scan")
        }

        var starts: [CMTime] = []
        var lastEnd = timeRange.start
        let minVisiblePTS = CMTimeSubtract(timeRange.start, CMTime(value: 1, timescale: 600))
        while let sample = output.copyNextSampleBuffer() {
            let pts = CMSampleBufferGetOutputPresentationTimeStamp(sample)
            if CMSampleBufferGetNumSamples(sample) > 0, pts.isNumeric, pts >= minVisiblePTS, pts < timeRange.end {
                starts.append(pts)
                let dur = CMSampleBufferGetOutputDuration(sample)
                let sampleEnd = (dur.isNumeric && dur.seconds > 0) ? CMTimeAdd(pts, dur) : pts
                if CMTimeCompare(sampleEnd, lastEnd) > 0 {
                    lastEnd = sampleEnd
                }
            }
        }
        guard reader.status == .completed else {
            throw reader.error ?? CompanionError.exportFailed("Source video could not be read completely")
        }
        try requireFrames(upTo: lastEnd, trackEnd: trackEnd, nominalFrameRate: nominalFrameRate, in: timeRange)

        starts.sort { $0 < $1 }
        return starts.enumerated().compactMap { index, frameStart in
            let start = max(frameStart, timeRange.start)
            let end = index + 1 < starts.count ? starts[index + 1] : timeRange.end
            return end > start ? CMTimeRange(start: start, end: end) : nil
        }
    }

    private static func requireFrames(
        upTo lastEnd: CMTime,
        trackEnd: CMTime,
        nominalFrameRate: Float,
        in timeRange: CMTimeRange
    ) throws {
        let expected = min(timeRange.end, trackEnd).seconds
        let tolerance = 0.1 + 1.0 / Double(max(1.0, nominalFrameRate))
        guard lastEnd.seconds >= expected - tolerance else {
            throw CompanionError.exportFailed(
                L10n.tr("error.incompleteVideoRead", lastEnd.seconds, expected)
            )
        }
    }

    private static func rotationDegrees(from transform: CGAffineTransform) -> Int {
        let angle = atan2(transform.b, transform.a)
        let degrees = Int(round(angle * 180.0 / .pi))
        return ((degrees % 360) + 360) % 360
    }
}
