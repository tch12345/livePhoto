@preconcurrency import AVFoundation
import CoreGraphics
import CoreImage
import CoreImage.CIFilterBuiltins
import CoreMedia
import CoreVideo
import Foundation
import ImageIO
import UIKit
import UniformTypeIdentifiers
import VideoToolbox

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
    /// A motion curve changes the speed.
    let smoothMotion: Bool
    /// Measured: the cover marks a real frame of the finished movie.
    let coverOnFrame: Bool
    let tooHeavy: Bool
    let wallpaperReady: Bool
    let wallpaperScore: Int
}

/// The two finished files of a Live Photo, measured after writing.
struct PairedLivePhoto: Sendable {
    let assetId: String
    let photoURL: URL
    let videoURL: URL
    let previewJPEGData: Data?
    let mode: String
    let durationSec: Double
    let width: Int
    let height: Int
    let fps: Double
    let frameCount: Int
    let smoothMotion: Bool
    let coverOnFrame: Bool
    let tooHeavy: Bool
    /// Never true for a kept photo: iOS compares it with the movie, and the app cannot.
    let wallpaperReady: Bool
    let wallpaperScore: Int
}

/// Contract for on-device video probing, frame preview extraction, and Lock Screen Live Photo creation.
protocol VideoStudioProcessing: Sendable {
    func probeVideo(url: URL) async throws -> StudioVideoMetadata
    func extractFramePreview(url: URL, timeSec: Double, maxSize: Int) async throws -> UIImage
    func renderPlayback(of url: URL, startSec: Double, durationSec: Double, keyframeSec: Double, edit: ClipEdit, collageVideos: [URL]) async throws -> URL
    func createLivePhoto(
        from url: URL,
        title: String,
        startSec: Double,
        durationSec: Double,
        keyframeSec: Double,
        losslessPassthrough: Bool,
        edit: ClipEdit,
        collageVideos: [URL],
        autoAdjustSize: PixelSize?,
        targetFPS: Double?,
        muted: Bool,
        info: SourceInfo,
        savesToPhotos: Bool,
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
///   encoding when scaling for the Lock Screen (`neededAdaptation`) or normalizing frame rate
/// - All three Apple Lock Screen metadata entries (`content.identifier`, `still-image-time` +
///   `live-photo-still-image-transform`, per-frame `live-photo-info`)
/// - Reopens and verifies the finalized `.mov` before saving natively via `PHAssetCreationRequest`
struct VideoStudioEngine: VideoStudioProcessing {
    /// A clip that starts later is encoded, because a copy can only begin at a key frame of the video.
    static let latestCopiedStart = 0.05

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
            hasAudio: !audioTracks.isEmpty,
            source: (try? await SourceInfo.read(from: asset)) ?? SourceInfo()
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
        edit: ClipEdit,
        collageVideos: [URL],
        autoAdjustSize: PixelSize?,
        targetFPS: Double?,
        muted: Bool,
        info: SourceInfo,
        savesToPhotos: Bool,
        destinationDir: URL,
        onProgress: @escaping @Sendable (Double, String) -> Void
    ) async throws -> StudioCreationResult {
        let stagingDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-studio-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: stagingDir, withIntermediateDirectories: true)
        ExportJournal.shared.begin()
        defer {
            ExportJournal.shared.end()
            try? FileManager.default.removeItem(at: stagingDir)
        }
        let showProgress = onProgress
        let onProgress: @Sendable (Double, String) -> Void = { share, step in
            ExportJournal.shared.reached(step)
            showProgress(share, step)
        }

        let made = try await makePair(
            from: url,
            startSec: startSec,
            durationSec: durationSec,
            keyframeSec: keyframeSec,
            losslessPassthrough: losslessPassthrough,
            edit: edit,
            collageVideos: collageVideos,
            autoAdjustSize: autoAdjustSize,
            targetFPS: targetFPS,
            muted: muted,
            info: info,
            stagingDir: stagingDir,
            onProgress: onProgress
        )

        // Step 4: Save natively into Photos via PHAssetCreationRequest
        if savesToPhotos {
            onProgress(0.88, L10n.tr("studio.create.savingPhotos"))
            try await PhotosSaver.add(photoURL: made.photoURL, videoURL: made.videoURL, info: info)
        }

        // Step 5: Persist finished pair to RecentMedia for instant Send-to-Android QR sharing
        onProgress(0.96, L10n.tr("studio.create.caching"))
        try FileManager.default.createDirectory(at: destinationDir, withIntermediateDirectories: true)
        let prefix = "studio-\(UUID().uuidString.lowercased())"
        let coverExt = made.photoURL.pathExtension.isEmpty ? "heic" : made.photoURL.pathExtension
        let finalPhotoURL = destinationDir.appendingPathComponent("\(prefix).\(coverExt)")
        let finalMovURL = destinationDir.appendingPathComponent("\(prefix).mov")
        try FileManager.default.moveItem(at: made.photoURL, to: finalPhotoURL)
        try FileManager.default.moveItem(at: made.videoURL, to: finalMovURL)

        var finalThumbURL: URL?
        if let previewJPEGData = made.previewJPEGData {
            let thumbURL = destinationDir.appendingPathComponent("\(prefix)-thumb.jpg")
            if (try? previewJPEGData.write(to: thumbURL, options: .atomic)) != nil {
                finalThumbURL = thumbURL
            }
        }

        onProgress(1.0, L10n.tr("studio.create.done"))

        let cleanTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        return StudioCreationResult(
            assetId: made.assetId,
            title: cleanTitle.isEmpty ? url.deletingPathExtension().lastPathComponent : cleanTitle,
            photoURL: finalPhotoURL,
            videoURL: finalMovURL,
            thumbnailURL: finalThumbURL,
            previewJPEGData: made.previewJPEGData,
            mode: made.mode,
            durationSec: made.durationSec,
            width: made.width,
            height: made.height,
            fps: made.fps,
            frameCount: made.frameCount,
            smoothMotion: made.smoothMotion,
            coverOnFrame: made.coverOnFrame,
            tooHeavy: made.tooHeavy,
            wallpaperReady: made.wallpaperReady,
            wallpaperScore: made.wallpaperScore
        )
    }

    /// A movie of a clip in the direction and turned as in `edit`, for the preview: a player shows a file as it is. A
    /// collage is drawn like the exported one. The speed of the motion is not in it, because the preview adds that.
    /// It starts at 0. The caller deletes the folder it lies in.
    func renderPlayback(
        of url: URL, startSec: Double, durationSec: Double, keyframeSec: Double, edit: ClipEdit, collageVideos: [URL]
    ) async throws -> URL {
        let meta = try await probeVideo(url: url)
        let scale = min(1, 960 / Double(max(meta.width, meta.height)))
        func even(_ side: Int) -> Int { max(2, Int((Double(side) * scale / 2).rounded()) * 2) }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("lp-direction-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var small = ClipEdit()
        (small.playback, small.quarterTurns, small.mirrored) = (edit.direction, edit.quarterTurns, edit.mirrored)
        if edit.isCollage { (small.panels, small.columns) = (edit.panels, edit.columns) }
        do {
            return try await makePair(
                from: url, startSec: startSec, durationSec: durationSec, keyframeSec: keyframeSec, losslessPassthrough: false, edit: small,
                collageVideos: collageVideos,
                autoAdjustSize: small.turnedSize(width: even(meta.width), height: even(meta.height)),
                targetFPS: neededAdaptation(video: meta.facts()).fps, stagingDir: folder
            ).videoURL
        } catch {
            try? FileManager.default.removeItem(at: folder)
            throw error
        }
    }

    /// Writes the HEIC and the paired MOV into `stagingDir` and reopens the movie to check it. Nothing is saved to Photos.
    /// `photo` replaces the cover frame with a finished JPEG, for a photo that must stay as it is.
    /// `autoAdjustSize` is the size after turning.
    /// `muted` leaves the sound out. `info` is written into both files; empty means today's date and nothing else.
    func makePair(
        from url: URL,
        startSec: Double,
        durationSec: Double,
        keyframeSec: Double,
        losslessPassthrough: Bool,
        edit: ClipEdit,
        collageVideos: [URL] = [],
        photo: URL? = nil,
        autoAdjustSize: PixelSize?,
        targetFPS: Double?,
        muted: Bool = false,
        info: SourceInfo = SourceInfo(),
        stagingDir: URL,
        onProgress: @escaping @Sendable (Double, String) -> Void = { _, _ in }
    ) async throws -> PairedLivePhoto {
        let meta = try await probeVideo(url: url)
        let assetId = UUID().uuidString.uppercased()
        let asset = AVURLAsset(url: url)
        let videoTracks = try await asset.loadTracks(withMediaType: .video)
        guard let videoTrack = videoTracks.first else {
            throw CompanionError.invalidMedia("No video track found")
        }
        let edit = losslessPassthrough ? ClipEdit() : edit
        // Sound does not fit a picture that runs backwards.
        let audioTrack = muted || edit.direction != .forward ? nil : (try? await asset.loadTracks(withMediaType: .audio))?.first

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
        let framed = edit.isFramed
        let effectiveResize = losslessPassthrough ? nil : (framed ? PixelSize(width: Int(ClipEdit.canvas.width), height: Int(ClipEdit.canvas.height)) : autoAdjustSize)
        let effectiveTargetFPS = losslessPassthrough ? nil : targetFPS
        let settling = edit.changesSpeed
        // Repeated frames make the motion stutter, so an encoded clip leaves them out. A clip that cannot be measured is
        // converted as it is.
        var repeatedTimes: [Double] = []
        let reading = try? await MotionMeter.measure(url: url, startSec: clampedStart, durationSec: clampedDuration)
        if !losslessPassthrough { repeatedTimes = reading?.repeatedTimes ?? [] }
        let needsCleanStartKeyframe = !losslessPassthrough && clampedStart > Self.latestCopiedStart
        let usePassthrough = meta.isPassthroughCompatible
            && effectiveResize == nil
            && effectiveTargetFPS == nil
            && !needsCleanStartKeyframe
            && (losslessPassthrough || !neededAdaptation(video: meta.facts()).lighter)
            && !settling
            && edit.wakeFit == .off
            && edit.direction == .forward
            && !edit.isTurned
            && repeatedTimes.isEmpty

        var collage: [CollageVideo] = []
        if edit.isCollage {
            for (idx, url) in collageVideos.enumerated() {
                let hasCustomCover = edit.panels.indices.contains(idx + 1) && edit.panels[idx + 1].coverSec != nil
                collage.append(try await CollageVideo(url: url, clipLength: clampedDuration, fullVideo: hasCustomCover))
            }
            guard collage.count == edit.panels.count - 1 else {
                throw CompanionError.invalidMedia(L10n.tr("error.videoNotFound"))
            }
        }

        let leftOut = repeatedTimes
        let turned = edit.turnedSize(width: meta.width, height: meta.height)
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
                            info: info,
                            outputURL: stagedMovURL
                        )
                        continuation.resume(returning: ("passthrough", nil))
                    } else {
                        let enlarged = edit.isEdited ? enlargedSize(width: Int32(turned.width), height: Int32(turned.height)).map(PixelSize.init) : nil
                        let outSize = effectiveResize ?? enlarged ?? turned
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
                            targetFPS: settling ? WallpaperReadiness.limits.maxFps : effectiveTargetFPS,
                            edit: edit,
                            collage: collage,
                            repeatedTimes: leftOut,
                            assetId: assetId,
                            info: info,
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
        if let photo {
            stagedCoverURL = try ImageEncoder.writeStillWithAssetId(photo: photo, assetId: assetId, outputDir: stagingDir)
        } else if let encodedCover {
            stagedCoverURL = try ImageEncoder.writeStill(encodedCover, assetId: assetId, info: info, outputDir: stagingDir)
        } else {
            stagedCoverURL = try await ImageEncoder.writeVideoFrameStillWithAssetId(
                asset: asset,
                timeSec: clampedKeyframe,
                assetId: assetId,
                info: info,
                outputDir: stagingDir
            )
        }
        let previewJPEGData = ImageEncoder.makePreviewJPEG(from: stagedCoverURL, maxPixelSize: 900)

        // Step 3: Reopen and verify the finalized MOV (all 3 Lock Screen metadata entries + real frame count)
        onProgress(0.76, L10n.tr("studio.create.verifying"))
        let verified = try await Self.verifyPairedMovie(at: stagedMovURL, assetId: assetId)

        // Compute honest readiness from measured output
        let measuredMeta = StudioVideoMetadata(
            url: stagedMovURL,
            fileName: stagedMovURL.lastPathComponent,
            fileSizeBytes: Int64((try? stagedMovURL.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0),
            durationSec: verified.durationSec,
            width: verified.width,
            height: verified.height,
            fps: verified.fps,
            codec: modeString == "passthrough" ? meta.codec : "hevc",
            isPassthroughCompatible: true,
            isHDR: modeString == "passthrough" ? meta.isHDR : false,
            rotationDegrees: 0,
            hasAudio: audioTrack != nil
        )
        let report = evaluateFinished(
            movie: measuredMeta.facts(), keyframeSec: min(verified.stillSec, verified.durationSec), motion: reading?.motion,
            isRepaired: !losslessPassthrough, forAndroid: false
        )
        return PairedLivePhoto(
            assetId: assetId,
            photoURL: stagedCoverURL,
            videoURL: stagedMovURL,
            previewJPEGData: previewJPEGData,
            mode: modeString,
            durationSec: verified.durationSec,
            width: verified.width,
            height: verified.height,
            fps: verified.fps,
            frameCount: verified.frameCount,
            smoothMotion: settling,
            coverOnFrame: verified.coverOnFrame,
            tooHeavy: neededAdaptation(video: measuredMeta.facts()).lighter,
            wallpaperReady: report.ready && verified.coverOnFrame && photo == nil
                && (settling || enlargedSize(width: Int32(verified.width), height: Int32(verified.height)) == nil),
            wallpaperScore: Int(report.score)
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
        info: SourceInfo,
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
        writer.metadata = [LockScreenMetadata.makeContentIdentifierItem(assetId: assetId)] + info.movieItems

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

    private static let rec709ColorSpace: CGColorSpace = {
        let tags: [CFString: Any] = [
            kCVImageBufferColorPrimariesKey: kCVImageBufferColorPrimaries_ITU_R_709_2,
            kCVImageBufferTransferFunctionKey: kCVImageBufferTransferFunction_ITU_R_709_2,
            kCVImageBufferYCbCrMatrixKey: kCVImageBufferYCbCrMatrix_ITU_R_709_2,
        ]
        return CVImageBufferCreateColorSpaceFromAttachments(tags as CFDictionary)?.takeRetainedValue()
            ?? CGColorSpace(name: CGColorSpace.itur_709)!
    }()

    /// A decoded frame in its own colours, HDR as bright as the movie shows it without HDR.
    static func picture(in buffer: CVPixelBuffer, isHDR: Bool) -> CIImage {
        CIImage(cvPixelBuffer: buffer, options: isHDR ? [.toneMapHDRtoSDR: true] : [.colorSpace: bufferColorSpace(buffer)])
    }

    private static func bufferColorSpace(_ buffer: CVPixelBuffer) -> CGColorSpace {
        guard CVBufferHasAttachment(buffer, kCVImageBufferTransferFunctionKey),
              let tags = CVBufferCopyAttachments(buffer, .shouldPropagate),
              let space = CVImageBufferCreateColorSpaceFromAttachments(tags)?.takeRetainedValue() else {
            return rec709ColorSpace
        }
        return space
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
        edit: ClipEdit,
        collage: [CollageVideo],
        repeatedTimes: [Double],
        assetId: String,
        info: SourceInfo,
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
        let clipLength = max(0.5, timeRange.duration.seconds)
        guard let order = FrameOrder(
            frames: sourceOffsets, repeated: repeatedTimes, length: clipLength,
            wantedCover: max(0.0, min(keyframeOffsetSec, clipLength)), playback: edit.direction
        ) else {
            throw CompanionError.exportFailed(L10n.tr("error.noVideoFrames"))
        }
        let coverOffset = order.cover
        let schedule = order.schedule

        let isWakePack = edit.wakeFit == .wake
        let timing = edit.timing(duration: clipLength, cover: coverOffset)
        let finished = timedClip(timing: timing)
        let (outLength, outCover, condensing) = (finished.duration, finished.cover, finished.condenses)
        let settling = edit.changesSpeed
        var targetFPS = targetFPS
        var sourceFPS = nominalFrameRate > 0 ? Double(nominalFrameRate) : 30.0
        if schedule != nil {
            sourceFPS = Double(order.frameCount) / clipLength
            if !settling && !condensing { targetFPS = sourceFPS < 23.5 ? 30 : sourceFPS > 60.5 ? 60 : nil }
        }
        // The videos of a collage have different frame times once repeats are left out, so they meet at 60 fps.
        let meets = !collage.isEmpty && (schedule != nil || collage.contains { $0.schedule != nil })
        if condensing {
            targetFPS = ClipEdit.limits.wakeFps
        } else if meets {
            targetFPS = 60
        }
        let encodeFPS = targetFPS ?? sourceFPS
        // Filling up a slow video by repeating frames would stutter, so frames in between are mixed.
        let blending = settling || meets || condensing || encodeFPS > sourceFPS + 0.5

        let outputOffsets: [Double]
        if isWakePack {
            let rate = ClipEdit.limits.wakeFps
            outputOffsets = (0..<Int((outLength * rate).rounded())).map { Double($0) / rate }
        } else if let rate = targetFPS {
            let before = Int((outCover * rate).rounded())
            let after = max(1, Int(((outLength - outCover) * rate).rounded(.down)))
            let preTimes = before > 0 ? (0..<before).map { outCover * Double($0) / Double(before) } : []
            let postTimes = (0..<after).map { outCover + (outLength - outCover) * Double($0) / Double(after) }
            outputOffsets = preTimes + postTimes
        } else {
            outputOffsets = order.shown
        }
        guard !outputOffsets.isEmpty else {
            throw CompanionError.exportFailed("No output frames computed")
        }
        let shownMoments = sourceMoments(timing: timing, times: outputOffsets)

        // The movie counts 600 units a second. Every time is rounded to that clock here, so a frame, its
        // live-photo-info entry and the cover agree exactly. A difference of 1/60000 s was refused by iOS.
        func movieTime(_ offset: Double) -> CMTime {
            CMTimeAdd(timeRange.start, CMTime(value: CMTimeValue((offset * 600).rounded()), timescale: 600))
        }

        let outputFrameRanges: [CMTimeRange] = outputOffsets.enumerated().compactMap { idx, relSec in
            let start = movieTime(relSec)
            let endSec = idx + 1 < outputOffsets.count ? outputOffsets[idx + 1] : outLength
            let end = movieTime(max(relSec + 1.0 / 600, endSec))
            return end > start ? CMTimeRange(start: start, end: end) : nil
        }

        let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mov)
        writer.metadata = [LockScreenMetadata.makeContentIdentifierItem(assetId: assetId)] + info.movieItems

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
                    AVVideoAverageBitRateKey: Int(WallpaperReadiness.limits.encodedBitRate),
                    // The average alone is only a wish. This stops at 30 Mbit/s, in bytes for each second.
                    kVTCompressionPropertyKey_DataRateLimits as String: [3_750_000, 1] as [NSNumber],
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
        if !condensing, let audioTrack {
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

        let panels = edit.panelRects
        /// Without framing the cover keeps the full size of the video.
        func divider(_ index: Int, _ track: AVAssetTrack, _ transform: CGAffineTransform) -> Int {
            guard edit.isFramed else { return 1 }
            var size = track.naturalSize.applying(transform)
            if index == 0, edit.quarterTurns % 2 == 1 { size = CGSize(width: size.height, height: size.width) }
            return Int(readDivider(
                videoWidth: abs(size.width), videoHeight: abs(size.height),
                panelWidth: panels[index].width, panelHeight: panels[index].height, zoom: edit.panels[index].zoom
            ))
        }
        let mainDivider = divider(0, videoTrack, preferredTransform)
        let mainLoop: LoopingSource?
        let source: FrameSource?
        if edit.isCollage, let customCover = edit.panels.first?.coverSec {
            let mainDuration = max(0.1, trackEnd.seconds)
            let fullRange = CMTimeRange(start: .zero, duration: CMTime(seconds: mainDuration, preferredTimescale: 600))
            let mainVideo = CollageVideo(
                asset: asset,
                track: videoTrack,
                transform: preferredTransform,
                isHDR: isHDR,
                duration: mainDuration,
                range: fullRange,
                schedule: nil
            )
            let offset = panelStartOffset(coverSec: customCover, clipCover: coverOffset, videoDuration: mainDuration)
            mainLoop = try LoopingSource(video: mainVideo, startOffset: offset, divider: mainDivider, turn: edit.turn)
            source = nil
        } else {
            mainLoop = nil
            source = try FrameSource(
                asset: asset, track: videoTrack, transform: preferredTransform, isHDR: isHDR, range: timeRange, divider: mainDivider,
                schedule: schedule, plan: order.plan, turn: edit.turn
            )
        }
        let extras = try collage.enumerated().map { idx, item in
            let offset = edit.panels.indices.contains(idx + 1)
                ? edit.panels[idx + 1].coverSec.map {
                    panelStartOffset(coverSec: $0, clipCover: coverOffset, videoDuration: item.duration)
                } ?? 0
                : 0
            return try LoopingSource(video: item, startOffset: offset, divider: divider(idx + 1, item.track, item.transform))
        }
        defer {
            source?.cancel()
            mainLoop?.cancel()
            extras.forEach { $0.cancel() }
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
        let outEnd = movieTime(outLength)
        let maxStillStart = CMTimeSubtract(outEnd, CMTime(value: 2, timescale: 600))
        let rawStillStart = movieTime(outCover)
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

        let ciContext = CIContext(options: [.cacheIntermediates: false])
        let canvasRect = CGRect(origin: .zero, size: outputSize.cgSize)
        let framed = edit.isFramed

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

        /// Core Image counts y upwards, the framing counts it downwards.
        func placed(_ image: CIImage, _ framing: Framing, in panel: CGRect, staysInside: Bool) -> CIImage {
            let extent = image.extent
            let spot = framing.drawnRect(source: extent.size, panel: panel.size, staysInside: staysInside)
            return image
                .transformed(by: CGAffineTransform(translationX: -extent.minX, y: -extent.minY))
                .transformed(
                    by: CGAffineTransform(scaleX: spot.width / extent.width, y: spot.height / extent.height),
                    highQualityDownsample: true
                )
                .transformed(by: CGAffineTransform(
                    translationX: panel.minX + spot.minX, y: canvasRect.height - panel.minY - spot.maxY
                ))
        }

        func upright(_ panel: CGRect) -> CGRect {
            CGRect(x: panel.minX, y: canvasRect.height - panel.maxY, width: panel.width, height: panel.height)
        }

        /// The finished picture on the canvas: one framed video, or the panels of a collage.
        func composed(_ images: [CIImage]) -> CIImage {
            guard framed else { return scaledToCanvas(images[0]) }
            var picture = CIImage(color: .black).cropped(to: canvasRect)
            if images.count > 1 {
                for (index, image) in images.enumerated() {
                    let area = upright(panels[index])
                    picture = placed(image, edit.panels[index], in: panels[index], staysInside: true)
                        .clampedToExtent().cropped(to: area)
                        .composited(over: picture)
                }
                return picture.cropped(to: canvasRect)
            }
            let front = placed(images[0], edit.panels[0], in: panels[0], staysInside: false)
            if front.extent.insetBy(dx: -0.5, dy: -0.5).contains(canvasRect) {
                return front.clampedToExtent().cropped(to: canvasRect)
            }
            if edit.blurredBackground {
                picture = placed(images[0], Framing(), in: panels[0], staysInside: false)
                    .clampedToExtent()
                    .applyingGaussianBlur(sigma: canvasRect.width * 0.05)
                    .applyingFilter("CIExposureAdjust", parameters: [kCIInputEVKey: -0.6])
                    .cropped(to: canvasRect)
            }
            return front.composited(over: picture).cropped(to: canvasRect)
        }

        let coverIdx = outputOffsets.lastIndex(where: { $0 <= outCover + 0.0005 }) ?? 0
        var coverImage: CGImage?
        var nextVideoIdx = 0
        var nextInfoIdx = 0
        var audioDone = (audioPipe == nil)

        while nextVideoIdx < outputOffsets.count || nextInfoIdx < outputFrameRanges.count || !audioDone {
            var progressed = false

            if nextVideoIdx < outputOffsets.count && videoInput.isReadyForMoreMediaData {
                try autoreleasepool {
                    let sourceSec = shownMoments[nextVideoIdx]
                    // Slow parts mix neighbouring frames; repeating one would stutter. The cover stays one real frame.
                    let blended = blending && nextVideoIdx != coverIdx
                    let mainImage = try mainLoop?.picture(at: sourceSec, blended: blended)
                        ?? source!.picture(at: sourceSec, blended: blended)
                    let images = try [mainImage]
                        + extras.map { try $0.picture(at: sourceSec, blended: blended) }
                    let picture = composed(images)
                    if nextVideoIdx == coverIdx {
                        // An unframed cover keeps the full size of the video.
                        let full = framed ? picture : images[0]
                        coverImage = ciContext.createCGImage(
                            full, from: full.extent, format: .RGBA8, colorSpace: rec709ColorSpace
                        )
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

                    let presentation = movieTime(outputOffsets[nextVideoIdx])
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
                audioPipe?.reader.cancelReading()
                throw writer.error ?? CompanionError.exportFailed("Writer failed during HEVC encode")
            }

            if !progressed {
                Thread.sleep(forTimeInterval: 0.005)
            }
        }

        do {
            try source?.finish()
        } catch {
            writer.cancelWriting()
            throw error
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
        /// Where the main frame is marked.
        let stillSec: Double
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
            stillSec: stillStart?.seconds ?? 0,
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

    static func orientation(from transform: CGAffineTransform) -> CGImagePropertyOrientation {
        switch rotationDegrees(from: transform) {
        case 90: return .right
        case 180: return .down
        case 270: return .left
        default: return .up
        }
    }

    private static func rotationDegrees(from transform: CGAffineTransform) -> Int {
        let angle = atan2(transform.b, transform.a)
        let degrees = Int(round(angle * 180.0 / .pi))
        return ((degrees % 360) + 360) % 360
    }
}

// MARK: - Decoding for the Encoded Path

private struct DecodedFrame {
    let timeSec: Double
    let image: CIImage
}

/// Decodes the frames of a clip that does not play forward. A video can only be read forwards, so it reads a few frames
/// at a time and keeps no more than those in memory.
private final class PlannedFrames {
    private let asset: AVURLAsset
    private let track: AVAssetTrack
    private let settings: [String: Any]
    private let start: CMTime
    /// The moment in the source clip and the moment at which it is shown, in the order of showing.
    private let plan: [(source: Double, shown: Double)]
    private var next = 0
    private var ready: [(time: Double, buffer: CVPixelBuffer)] = []

    init(asset: AVURLAsset, track: AVAssetTrack, settings: [String: Any], start: CMTime, plan: [(source: Double, shown: Double)]) {
        (self.asset, self.track, self.settings, self.start, self.plan) = (asset, track, settings, start, plan)
    }

    /// nil after the last frame.
    func read() throws -> (shown: Double, buffer: CVPixelBuffer)? {
        guard next < plan.count else { return nil }
        let wanted = plan[next]
        if found(wanted.source) == nil { try load(from: next) }
        guard let buffer = found(wanted.source) else {
            throw CompanionError.exportFailed("Source video could not be read completely")
        }
        next += 1
        return (wanted.shown, buffer)
    }

    /// The nearest one counts: a read can also return the end of the frame before the wanted ones.
    private func found(_ moment: Double) -> CVPixelBuffer? {
        guard let nearest = ready.min(by: { abs($0.time - moment) < abs($1.time - moment) }),
              abs(max(0, nearest.time) - moment) < 0.001 else { return nil }
        return nearest.buffer
    }

    private func load(from first: Int) throws {
        // Eight 1080p frames take 64 MB, and a 4K frame is four times as large.
        let large = ready.first.map { CVPixelBufferGetWidth($0.buffer) * CVPixelBufferGetHeight($0.buffer) > 3_000_000 } ?? true
        ready = []
        let moments = plan[first..<min(first + (large ? 3 : 8), plan.count)].map(\.source)
        let reader = try AVAssetReader(asset: asset)
        func time(_ seconds: Double) -> CMTime { CMTimeAdd(start, CMTime(seconds: seconds, preferredTimescale: 60000)) }
        reader.timeRange = CMTimeRange(start: CMTimeMaximum(.zero, time(moments.min()! - 0.002)), end: time(moments.max()! + 0.002))
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: settings)
        guard reader.canAdd(output) else { throw CompanionError.exportFailed("Could not read video track") }
        reader.add(output)
        guard reader.startReading() else { throw reader.error ?? CompanionError.exportFailed("Could not start reading source video") }
        while let sample = output.copyNextSampleBuffer() {
            guard let buffer = CMSampleBufferGetImageBuffer(sample) else { continue }
            ready.append((CMTimeSubtract(CMSampleBufferGetOutputPresentationTimeStamp(sample), start).seconds, buffer))
        }
        guard reader.status == .completed else {
            throw reader.error ?? CompanionError.exportFailed("Source video could not be read completely")
        }
    }
}

/// Decodes one video in order and hands out the picture on screen at a moment. Moments must not go back.
private final class FrameSource {
    private let reader: AVAssetReader
    private let output: AVAssetReaderTrackOutput
    private let start: CMTime
    private let isHDR: Bool
    private let orientation: CGImagePropertyOrientation
    private var current: DecodedFrame?
    private var upcoming: DecodedFrame?
    private let schedule: FrameSchedule?
    /// Turned by the user, after the stored rotation.
    private let turn: CGImagePropertyOrientation
    private var planned: PlannedFrames?
    private var planFailure: Error?

    /// With a `schedule`, repeated frames are skipped and the others get their new times.
    /// With a `plan`, the frames are shown in its order instead. `divider` 2 reads half of the width and height.
    init(
        asset: AVURLAsset, track: AVAssetTrack, transform: CGAffineTransform, isHDR: Bool, range: CMTimeRange, divider: Int,
        schedule: FrameSchedule? = nil, plan: [(source: Double, shown: Double)]? = nil,
        turn: CGImagePropertyOrientation = .up
    ) throws {
        self.schedule = schedule
        start = range.start
        self.isHDR = isHDR
        orientation = VideoStudioEngine.orientation(from: transform)
        self.turn = turn
        reader = try AVAssetReader(asset: asset)
        reader.timeRange = range
        // HDR frames in the decoder's own format (video range) are its own buffers, and tone mapping them kept up to 2 GB
        // in memory for a collage. Full range makes AVFoundation copy each frame: the same picture, 150 MB.
        let pixelFormat = isHDR ? kCVPixelFormatType_420YpCbCr10BiPlanarFullRange : kCVPixelFormatType_32BGRA
        var settings = [kCVPixelBufferPixelFormatTypeKey as String: Int(pixelFormat)]
        if divider > 1 {
            settings[kCVPixelBufferWidthKey as String] = Int(track.naturalSize.width) / divider / 2 * 2
            settings[kCVPixelBufferHeightKey as String] = Int(track.naturalSize.height) / divider / 2 * 2
        }
        output = AVAssetReaderTrackOutput(track: track, outputSettings: settings)
        if let plan {
            planned = PlannedFrames(asset: asset, track: track, settings: settings, start: range.start, plan: plan)
        } else {
            guard reader.canAdd(output) else { throw failure }
            reader.add(output)
            guard reader.startReading() else { throw failure }
        }
        current = read()
        upcoming = read()
        guard current != nil else { throw failure }
    }

    private var failure: Error {
        planFailure ?? reader.error ?? CompanionError.exportFailed("Source video could not be read completely")
    }

    private func read() -> DecodedFrame? {
        if let planned {
            do {
                return try planned.read().map { DecodedFrame(timeSec: $0.shown, image: picture(in: $0.buffer)) }
            } catch {
                planFailure = error
                return nil
            }
        }
        while let sample = output.copyNextSampleBuffer() {
            guard let buffer = CMSampleBufferGetImageBuffer(sample) else { continue }
            var time = max(0, CMTimeSubtract(CMSampleBufferGetOutputPresentationTimeStamp(sample), start).seconds)
            if let schedule {
                guard let newTime = schedule.newTime(of: time) else { continue }
                time = newTime
            }
            return DecodedFrame(timeSec: time, image: picture(in: buffer))
        }
        return nil
    }

    private func picture(in buffer: CVPixelBuffer) -> CIImage {
        VideoStudioEngine.picture(in: buffer, isHDR: isHDR).oriented(orientation).oriented(turn)
    }

    /// `blended` mixes the two frames around the moment.
    func picture(at time: Double, blended: Bool) throws -> CIImage {
        while let next = upcoming, next.timeSec <= time + 0.001 {
            current = next
            upcoming = read()
        }
        guard planFailure == nil, reader.status != .failed, let current else { throw failure }
        guard blended, let next = upcoming, next.timeSec > current.timeSec else { return current.image }
        let mix = max(0, min(1, (time - current.timeSec) / (next.timeSec - current.timeSec)))
        guard mix > 0.02 else { return current.image }
        let blend = CIFilter.dissolveTransition()
        blend.inputImage = current.image
        blend.targetImage = next.image
        blend.time = Float(mix)
        return blend.outputImage?.cropped(to: current.image.extent) ?? current.image
    }

    /// Reads to the end. nil means "finished" or "failed" while reading; only the status tells them apart.
    func finish() throws {
        while upcoming != nil { upcoming = read() }
        if planned != nil {
            // Every planned frame was looked for by its time, so none can be missing here.
            if let planFailure { throw planFailure }
            return
        }
        guard reader.status == .completed else { throw failure }
    }

    func cancel() { reader.cancelReading() }
}

/// One of the videos added to a collage.
private struct CollageVideo: @unchecked Sendable {
    let asset: AVURLAsset
    let track: AVAssetTrack
    let transform: CGAffineTransform
    let isHDR: Bool
    let duration: Double
    /// The part of the video a clip can use; a shorter video starts again.
    let range: CMTimeRange
    /// Set when repeated frames are left out.
    let schedule: FrameSchedule?

    init(
        asset: AVURLAsset,
        track: AVAssetTrack,
        transform: CGAffineTransform,
        isHDR: Bool,
        duration: Double,
        range: CMTimeRange,
        schedule: FrameSchedule?
    ) {
        self.asset = asset
        self.track = track
        self.transform = transform
        self.isHDR = isHDR
        self.duration = duration
        self.range = range
        self.schedule = schedule
    }

    init(url: URL, clipLength: Double, fullVideo: Bool = false) async throws {
        let meta = try await VideoStudioEngine().probeVideo(url: url)
        asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else {
            throw CompanionError.invalidMedia(L10n.tr("error.noVideoTrack"))
        }
        self.track = track
        transform = try await track.load(.preferredTransform)
        isHDR = meta.isHDR
        duration = meta.durationSec
        let used = fullVideo ? meta.durationSec : min(meta.durationSec, clipLength)
        range = CMTimeRange(start: .zero, duration: CMTime(seconds: used, preferredTimescale: 600))
        // A video that cannot be measured is used as it is.
        if let reading = try? await MotionMeter.measure(url: url, startSec: 0, durationSec: used), !reading.motion.repeated.isEmpty {
            let copies = Set(reading.motion.repeated.map(Int.init))
            let kept = reading.times.enumerated().filter { !copies.contains($0.offset) }.map(\.element)
            if let first = kept.first {
                schedule = FrameSchedule(kept: kept, cover: first, length: used)
            } else {
                schedule = nil
            }
        } else {
            schedule = nil
        }
    }
}

/// Starts again when the video is shorter than the clip, or when phase-shifted for a per-panel cover frame.
private final class LoopingSource {
    private let video: CollageVideo
    private let startOffset: Double
    private let divider: Int
    private let turn: CGImagePropertyOrientation
    private var source: FrameSource
    private var round = 0

    init(video: CollageVideo, startOffset: Double = 0, divider: Int, turn: CGImagePropertyOrientation = .up) throws {
        self.video = video
        self.startOffset = max(0, startOffset)
        self.divider = divider
        self.turn = turn
        source = try Self.open(video, divider: divider, turn: turn)
    }

    private static func open(_ video: CollageVideo, divider: Int, turn: CGImagePropertyOrientation) throws -> FrameSource {
        try FrameSource(
            asset: video.asset, track: video.track, transform: video.transform, isHDR: video.isHDR,
            range: video.range, divider: divider, schedule: video.schedule, turn: turn
        )
    }

    func picture(at time: Double, blended: Bool) throws -> CIImage {
        let length = max(0.1, video.duration)
        let shifted = time + startOffset
        let wanted = Int(shifted / length)
        if wanted != round {
            try source.finish()
            source = try Self.open(video, divider: divider, turn: turn)
            round = wanted
        }
        return try source.picture(at: shifted - Double(wanted) * length, blended: blended)
    }

    func cancel() { source.cancel() }
}
