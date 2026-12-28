@preconcurrency import AVFoundation
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import Photos

// MARK: - Protocol

/// Contract for assembling an Android Motion Photo or video into a native iOS Live Photo in Photos.
protocol LivePhotoAssembling: Sendable {
    func importAndroidUploadAsLivePhoto(
        uploadedFileURL: URL,
        originalFilename: String
    ) async throws -> ImportedLivePhotoResult
}

// MARK: - Implementation

/// Converts an Android Motion Photo (`.jpg`) or short video into a paired HEIC + QuickTime `.mov`
/// with all three Lock Screen Live Wallpaper metadata entries and saves it via PhotoKit.
struct LivePhotoAssembler: LivePhotoAssembling {
    private let codec: any MotionPhotoCoding

    init(codec: any MotionPhotoCoding = MotionPhotoCodec()) {
        self.codec = codec
    }

    // MARK: Public Entry Point

    func importAndroidUploadAsLivePhoto(
        uploadedFileURL: URL,
        originalFilename: String
    ) async throws -> ImportedLivePhotoResult {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-android-in-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let uploadedData = try Data(contentsOf: uploadedFileURL)
        let assetId = UUID().uuidString.uppercased()

        let inputVideoURL = tempDir.appendingPathComponent("source.mp4")
        let coverOutputURL: URL
        let previewJPEGData: Data?
        let presentationTimestampUs: Int64

        if codec.looksLikeISOVideo(uploadedData) {
            // Also support direct video uploads from Android Chrome (`video/*`).
            try uploadedData.write(to: inputVideoURL, options: .atomic)
            let asset = AVURLAsset(url: inputVideoURL)
            let duration = try await asset.load(.duration)
            let durationSec = max(0.0, CMTimeGetSeconds(duration))
            let midSec = durationSec.isFinite ? durationSec * 0.5 : 0.0
            presentationTimestampUs = Int64((midSec * 1_000_000.0).rounded())
            let cover = try await ImageEncoder.writeVideoFrameStillWithAssetId(
                asset: asset,
                timeSec: midSec,
                assetId: assetId,
                outputDir: tempDir
            )
            coverOutputURL = cover
            previewJPEGData = ImageEncoder.makePreviewJPEG(from: cover, maxPixelSize: 1200)
        } else {
            // Standard Android Motion Photo `.jpg` (Pixel / Xiaomi / Samsung / OPPO / vivo).
            let parsed = try codec.parse(uploadedData)
            presentationTimestampUs = parsed.presentationTimestampUs
            try parsed.mp4Data.write(to: inputVideoURL, options: .atomic)
            coverOutputURL = try ImageEncoder.writeStillWithAssetId(
                jpegData: parsed.jpegData,
                assetId: assetId,
                outputDir: tempDir
            )
            previewJPEGData = ImageEncoder.makePreviewJPEG(from: parsed.jpegData, maxPixelSize: 1200)
        }

        let movOutputURL = tempDir.appendingPathComponent("paired.mov")
        let actualDuration = try await remuxToPairedLivePhotoMov(
            inputVideoURL: inputVideoURL,
            outputMovURL: movOutputURL,
            assetId: assetId,
            presentationTimestampUs: presentationTimestampUs
        )

        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            throw CompanionError.writeFailed(L10n.tr("error.photosAddDenied"))
        }

        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            request.addResource(with: .photo, fileURL: coverOutputURL, options: nil)
            request.addResource(with: .pairedVideo, fileURL: movOutputURL, options: nil)
        }

        let cleanTitle = (originalFilename as NSString).deletingPathExtension
        return ImportedLivePhotoResult(
            previewJPEGData: previewJPEGData,
            title: cleanTitle.isEmpty ? "Android Motion Photo" : cleanTitle,
            durationSec: actualDuration
        )
    }

    // MARK: Paired QuickTime Remuxer

    /// Losslessly remuxes an Android Motion Photo `.mp4` into an Apple QuickTime `.mov` with:
    /// 1. Top-level `com.apple.quicktime.content.identifier` = `assetId`
    /// 2. `mdta/com.apple.quicktime.still-image-time` + `live-photo-still-image-transform`
    /// 3. Per-frame `mdta/com.apple.quicktime.live-photo-info` (Lock Screen wallpaper compatible)
    private func remuxToPairedLivePhotoMov(
        inputVideoURL: URL,
        outputMovURL: URL,
        assetId: String,
        presentationTimestampUs: Int64
    ) async throws -> Double {
        let asset = AVURLAsset(url: inputVideoURL)
        let duration = try await asset.load(.duration)
        let durationSec = CMTimeGetSeconds(duration)
        guard durationSec.isFinite && durationSec > 0.05 else {
            throw CompanionError.invalidMedia("Embedded video duration is too short")
        }

        let videoTracks = try await asset.loadTracks(withMediaType: .video)
        guard let videoTrack = videoTracks.first else {
            throw CompanionError.invalidMedia("No video track found in Motion Photo")
        }
        let audioTracks = (try? await asset.loadTracks(withMediaType: .audio)) ?? []
        let audioTrack = audioTracks.first

        let sourceClock = try await videoTrack.load(.naturalTimeScale)
        let (preferredTransform, naturalSize, nominalFrameRate, videoFormatDescs) = try await videoTrack.load(
            .preferredTransform,
            .naturalSize,
            .nominalFrameRate,
            .formatDescriptions
        )
        let audioFormatDescs: [CMFormatDescription]
        if let audioTrack {
            audioFormatDescs = (try? await audioTrack.load(.formatDescriptions)) ?? []
        } else {
            audioFormatDescs = []
        }

        let timeRange = CMTimeRange(start: .zero, duration: duration)

        let stillSec: Double
        if presentationTimestampUs >= 0 {
            let requested = Double(presentationTimestampUs) / 1_000_000.0
            stillSec = max(0.0, min(requested, max(0.0, durationSec - 0.05)))
        } else {
            stillSec = durationSec * 0.5
        }

        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let frames = (try? LockScreenMetadata.collectFrameTimes(of: videoTrack, in: asset, timeRange: timeRange)) ?? []
                    let dur = try Self.performRemuxBlocking(
                        asset: asset,
                        videoTrack: videoTrack,
                        audioTrack: audioTrack,
                        preferredTransform: preferredTransform,
                        naturalSize: naturalSize,
                        nominalFrameRate: nominalFrameRate,
                        sourceClock: sourceClock,
                        videoFormatDesc: videoFormatDescs.first,
                        audioFormatDesc: audioFormatDescs.first,
                        timeRange: timeRange,
                        durationSec: durationSec,
                        stillSec: stillSec,
                        frames: frames,
                        assetId: assetId,
                        outputMovURL: outputMovURL
                    )
                    continuation.resume(returning: dur)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private final class RemuxProgressBox: @unchecked Sendable {
        var framesAppended = 0
        var writeError: Error?
        var videoDone = false
        var audioDone = false
        var infoDone = false
        var nextFrameIdx = 0
    }

    private static func performRemuxBlocking(
        asset: AVURLAsset,
        videoTrack: AVAssetTrack,
        audioTrack: AVAssetTrack?,
        preferredTransform: CGAffineTransform,
        naturalSize: CGSize,
        nominalFrameRate: Float,
        sourceClock: CMTimeScale,
        videoFormatDesc: CMFormatDescription?,
        audioFormatDesc: CMFormatDescription?,
        timeRange: CMTimeRange,
        durationSec: Double,
        stillSec: Double,
        frames: [CMTimeRange],
        assetId: String,
        outputMovURL: URL
    ) throws -> Double {
        if FileManager.default.fileExists(atPath: outputMovURL.path) {
            try FileManager.default.removeItem(at: outputMovURL)
        }

        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = timeRange

        let writer = try AVAssetWriter(outputURL: outputMovURL, fileType: .mov)

        // 1. Top-level QuickTime ContentIdentifier
        writer.metadata = [LockScreenMetadata.makeContentIdentifierItem(assetId: assetId)]

        // 2. Video track (lossless passthrough for H.264/HEVC, HEVC fallback otherwise)
        let subType = videoFormatDesc.map { LockScreenMetadata.fourCCString(CMFormatDescriptionGetMediaSubType($0)).lowercased() } ?? ""
        let canPassthrough = (subType == "avc1" || subType == "avc3" || subType == "hvc1" || subType == "hev1")

        let videoReaderSettings: [String: Any]? = canPassthrough ? nil : [
            kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA),
        ]
        let videoReaderOutput = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: videoReaderSettings)
        videoReaderOutput.alwaysCopiesSampleData = false
        guard reader.canAdd(videoReaderOutput) else {
            throw CompanionError.exportFailed("Could not read video track")
        }
        reader.add(videoReaderOutput)

        let videoWriterSettings: [String: Any]?
        if canPassthrough {
            videoWriterSettings = nil
        } else {
            let width = max(2, Int(abs(naturalSize.width)))
            let height = max(2, Int(abs(naturalSize.height)))
            let fps = max(24, Int(round(nominalFrameRate > 0 ? nominalFrameRate : 30)))
            videoWriterSettings = [
                AVVideoCodecKey: AVVideoCodecType.hevc,
                AVVideoWidthKey: width,
                AVVideoHeightKey: height,
                AVVideoCompressionPropertiesKey: [
                    AVVideoAverageBitRateKey: max(6_000_000, width * height * 6),
                    AVVideoExpectedSourceFrameRateKey: fps,
                ],
            ]
        }

        let videoWriterInput = AVAssetWriterInput(
            mediaType: .video,
            outputSettings: videoWriterSettings,
            sourceFormatHint: canPassthrough ? videoFormatDesc : nil
        )
        videoWriterInput.expectsMediaDataInRealTime = false
        // The clock of the source holds every frame exactly, see `VideoStudioEngine`.
        videoWriterInput.mediaTimeScale = max(600, sourceClock)
        videoWriterInput.transform = preferredTransform
        guard writer.canAdd(videoWriterInput) else {
            throw CompanionError.exportFailed("Could not add video writer input")
        }
        writer.add(videoWriterInput)

        // 3. Optional Audio track (lossless passthrough)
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

        // 4. Per-frame `live-photo-info` metadata track (for iOS Lock Screen wallpaper compatibility)
        var infoWriterInput: AVAssetWriterInput?
        var infoAdaptor: AVAssetWriterInputMetadataAdaptor?
        if !frames.isEmpty && abs(naturalSize.width) > 0 && abs(naturalSize.height) > 0 {
            if let infoFormat = try? LockScreenMetadata.createLivePhotoInfoFormat(frameSize: naturalSize) {
                let infoIn = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: infoFormat)
                infoIn.expectsMediaDataInRealTime = false
                infoIn.mediaTimeScale = max(600, sourceClock)
                if writer.canAdd(infoIn) {
                    writer.add(infoIn)
                    infoWriterInput = infoIn
                    infoAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: infoIn)
                }
            }
        }

        // 5. `still-image-time` + `live-photo-still-image-transform` timed metadata track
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
            throw reader.error ?? CompanionError.exportFailed("Could not start reading MP4")
        }
        guard writer.startWriting() else {
            throw writer.error ?? CompanionError.exportFailed("Could not start writing MOV")
        }
        writer.startSession(atSourceTime: timeRange.start)

        // Append still-image-time group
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
        let stillStart = CMTimeAdd(timeRange.start, CMTime(seconds: stillSec, preferredTimescale: 600))
        let stillRange = CMTimeRange(start: stillStart, duration: CMTime(value: 1, timescale: 600))
        guard metaAdaptor.append(AVTimedMetadataGroup(items: stillItems, timeRange: stillRange)) else {
            throw writer.error ?? CompanionError.exportFailed("Could not write still-image-time metadata")
        }
        metaWriterInput.markAsFinished()

        let state = RemuxProgressBox()
        let group = DispatchGroup()
        let queue = DispatchQueue(label: "com.livephotostudio.ios.remux", qos: .userInitiated)
        let incompleteError = CompanionError.exportFailed("Video stream ended unexpectedly")

        group.enter()
        videoWriterInput.requestMediaDataWhenReady(on: queue) {
            while videoWriterInput.isReadyForMoreMediaData {
                if state.videoDone { return }
                if let sample = videoReaderOutput.copyNextSampleBuffer() {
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

        if let infoIn = infoWriterInput, let adaptor = infoAdaptor {
            group.enter()
            infoIn.requestMediaDataWhenReady(on: queue) {
                while infoIn.isReadyForMoreMediaData {
                    if state.infoDone { return }
                    guard state.nextFrameIdx < frames.count else {
                        state.infoDone = true
                        infoIn.markAsFinished()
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
                    if !adaptor.append(AVTimedMetadataGroup(items: [item], timeRange: frame)) {
                        state.writeError = writer.error ?? incompleteError
                        state.infoDone = true
                        infoIn.markAsFinished()
                        group.leave()
                        return
                    }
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
            writer.cancelWriting()
            reader.cancelReading()
            throw err
        }
        guard reader.status == .completed else {
            writer.cancelWriting()
            throw reader.error ?? CompanionError.exportFailed("Reader did not complete")
        }
        guard state.framesAppended > 0 else {
            writer.cancelWriting()
            throw CompanionError.exportFailed("No video frames written")
        }

        let finishSem = DispatchSemaphore(value: 0)
        writer.finishWriting {
            finishSem.signal()
        }
        finishSem.wait()

        guard writer.status == .completed else {
            throw writer.error ?? CompanionError.exportFailed("Writer failed to finalize MOV")
        }
        return durationSec
    }
}
