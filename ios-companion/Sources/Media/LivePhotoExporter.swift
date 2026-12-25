@preconcurrency import AVFoundation
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import Photos

// MARK: - Protocol

/// Contract for exporting unmodified Live Photos from PhotoKit and packaging Android Motion Photos.
protocol LivePhotoExporting: Sendable {
    func exportUnmodifiedLivePhoto(
        localIdentifier: String,
        to outputDir: URL
    ) async throws -> ExportedLivePhotoPair

    func convertLivePhotoToAndroidMotionPhoto(
        photoURL: URL,
        movURL: URL,
        outputDir: URL
    ) async throws -> AndroidMotionBuildResult

    func writeAssetResource(
        _ resource: PHAssetResource,
        to url: URL,
        options: PHAssetResourceRequestOptions
    ) async throws
}

// MARK: - Implementation

/// Exports unmodified `.HEIC`/`.JPG` + `.MOV` pairs via `PHAssetResourceManager`, reads
/// `still-image-time`, losslessly remuxes `.mov` to clean `.mp4` via `AVMutableComposition`,
/// and assembles standard Android Motion Photos (`MVIMG_*.jpg`).
struct LivePhotoExporter: LivePhotoExporting {
    private let codec: any MotionPhotoCoding

    init(codec: any MotionPhotoCoding = MotionPhotoCodec()) {
        self.codec = codec
    }

    // MARK: PhotoKit Unmodified Export

    func exportUnmodifiedLivePhoto(
        localIdentifier: String,
        to outputDir: URL
    ) async throws -> ExportedLivePhotoPair {
        guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [localIdentifier], options: nil).firstObject else {
            throw CompanionError.photoLibrary("无法读取所选照片，请确认已授权相册访问权限。\nCould not access selected asset.")
        }

        let resources = PHAssetResource.assetResources(for: asset)
        let photoRes = resources.first(where: { $0.type == .fullSizePhoto })
            ?? resources.first(where: { $0.type == .photo })
        let videoRes = resources.first(where: { $0.type == .fullSizePairedVideo })
            ?? resources.first(where: { $0.type == .pairedVideo })

        guard let photoRes, let videoRes else {
            throw CompanionError.photoLibrary("所选照片不是实况照片（缺少配对视频）。请选择带有 LIVE 标记的照片。\nSelected item is not a Live Photo.")
        }

        let opts = PHAssetResourceRequestOptions()
        opts.isNetworkAccessAllowed = true

        let photoExt = (photoRes.originalFilename as NSString).pathExtension
        let photoFile = outputDir.appendingPathComponent("source.\(photoExt.isEmpty ? "HEIC" : photoExt)")
        let movExt = (videoRes.originalFilename as NSString).pathExtension
        let movFile = outputDir.appendingPathComponent("source.\(movExt.isEmpty ? "MOV" : movExt)")

        try await writeAssetResource(photoRes, to: photoFile, options: opts)
        try await writeAssetResource(videoRes, to: movFile, options: opts)

        return ExportedLivePhotoPair(photoURL: photoFile, videoURL: movFile)
    }

    func writeAssetResource(
        _ resource: PHAssetResource,
        to url: URL,
        options: PHAssetResourceRequestOptions
    ) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            PHAssetResourceManager.default().writeData(for: resource, toFile: url, options: options) { error in
                if let error {
                    continuation.resume(throwing: error)
                } else {
                    continuation.resume(returning: ())
                }
            }
        }
    }

    // MARK: Mode 1 — iPhone Live Photo -> Android Motion Photo

    func convertLivePhotoToAndroidMotionPhoto(
        photoURL: URL,
        movURL: URL,
        outputDir: URL
    ) async throws -> AndroidMotionBuildResult {
        // 1. Convert full-resolution cover image to quality 0.95 JPEG while preserving resolution & EXIF orientation.
        let coverJPEGData = try ImageEncoder.encodeFullResJPEG(from: photoURL, quality: 0.95)
        let previewJPEGData = ImageEncoder.makePreviewJPEG(from: photoURL, maxPixelSize: 1200) ?? coverJPEGData

        // 2. Determine still-image-time from the paired .MOV (or fall back to midpoint).
        let movAsset = AVURLAsset(url: movURL)
        let duration = (try? await movAsset.load(.duration)) ?? .zero
        let durationSec = CMTimeGetSeconds(duration)
        let safeDuration = durationSec.isFinite && durationSec > 0 ? durationSec : 0
        let stillTimeSec = await extractStillImageTimeSec(from: movAsset) ?? (safeDuration > 0 ? safeDuration * 0.5 : -1)

        // 3. Remux .MOV -> guaranteed clean ISO .MP4 (NEVER silently embed raw `ftypqt` MOV, which
        // Samsung Gallery & Google Photos reject as static JPEGs).
        let mp4URL = outputDir.appendingPathComponent("paired-\(UUID().uuidString).mp4")
        let videoData = try await remuxMovToCleanMP4(movAsset: movAsset, outputURL: mp4URL)
        try? FileManager.default.removeItem(at: mp4URL)

        // 4. Assemble standard Android Motion Photo (`MVIMG_*.jpg`).
        let motionPhotoData = try codec.build(
            jpegData: coverJPEGData,
            mp4Data: videoData,
            keyframeOffsetSec: stillTimeSec
        )

        let timestamp = Int(Date().timeIntervalSince1970)
        let filename = "MVIMG_\(timestamp).jpg"
        let outURL = outputDir.appendingPathComponent(filename)
        try motionPhotoData.write(to: outURL, options: .atomic)

        return AndroidMotionBuildResult(
            outputURL: outURL,
            previewJPEGData: previewJPEGData,
            filename: filename,
            fileSizeBytes: motionPhotoData.count
        )
    }

    // MARK: Still-Image-Time Extraction & Clean MP4 Remux

    private func extractStillImageTimeSec(from asset: AVURLAsset) async -> Double? {
        guard let metaTracks = try? await asset.loadTracks(withMediaType: .metadata) else {
            return nil
        }
        for track in metaTracks {
            guard let reader = try? AVAssetReader(asset: asset) else { continue }
            let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
            let adaptor = AVAssetReaderOutputMetadataAdaptor(assetReaderTrackOutput: output)
            guard reader.canAdd(output) else { continue }
            reader.add(output)
            guard reader.startReading() else { continue }
            while let group = adaptor.nextTimedMetadataGroup() {
                for item in group.items {
                    let id = item.identifier?.rawValue ?? ""
                    let keyStr = (item.key as? String) ?? ""
                    if id == LockScreenMetadata.stillImageTimeIdentifier
                        || keyStr == "com.apple.quicktime.still-image-time" {
                        let sec = CMTimeGetSeconds(group.timeRange.start)
                        if sec.isFinite && sec >= 0 {
                            reader.cancelReading()
                            return sec
                        }
                    }
                }
            }
        }
        return nil
    }

    private func remuxMovToCleanMP4(movAsset: AVURLAsset, outputURL: URL) async throws -> Data {
        let videoTracks = try await movAsset.loadTracks(withMediaType: .video)
        guard let srcVideo = videoTracks.first else {
            throw CompanionError.invalidMedia("No video track in Live Photo")
        }
        let videoTransform = try await srcVideo.load(.preferredTransform)
        let naturalSize = try await srcVideo.load(.naturalSize)
        let audioTrack = (try? await movAsset.loadTracks(withMediaType: .audio))?.first

        // Pass 1: Lossless passthrough remux into a clean ISO `.mp4` container (`moov` at front,
        // no QuickTime `mdta` tracks).
        if let passthroughData = try? await writeMP4(
            asset: movAsset,
            videoTrack: srcVideo,
            audioTrack: audioTrack,
            transform: videoTransform,
            naturalSize: naturalSize,
            outputURL: outputURL,
            reencode: false
        ), Self.isCleanMP4(passthroughData) {
            return passthroughData
        }

        // Pass 2: Clean high-bitrate H.264 + AAC `.mp4` re-encode if QuickTime track atoms prevented
        // passthrough `.mp4` muxing — guarantees Android & Samsung Gallery can decode the video.
        let encodedData = try await writeMP4(
            asset: movAsset,
            videoTrack: srcVideo,
            audioTrack: audioTrack,
            transform: videoTransform,
            naturalSize: naturalSize,
            outputURL: outputURL,
            reencode: true
        )
        guard Self.isCleanMP4(encodedData) else {
            throw CompanionError.exportFailed("Generated video is not a valid ISO MP4")
        }
        return encodedData
    }

    private func writeMP4(
        asset: AVURLAsset,
        videoTrack: AVAssetTrack,
        audioTrack: AVAssetTrack?,
        transform: CGAffineTransform,
        naturalSize: CGSize,
        outputURL: URL,
        reencode: Bool
    ) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    if FileManager.default.fileExists(atPath: outputURL.path) {
                        try FileManager.default.removeItem(at: outputURL)
                    }
                    let reader = try AVAssetReader(asset: asset)
                    let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mp4)
                    writer.shouldOptimizeForNetworkUse = true

                    let videoReaderOutput: AVAssetReaderTrackOutput
                    let videoWriterInput: AVAssetWriterInput
                    if reencode {
                        let w = max(2, Int(abs(naturalSize.width).rounded()) & ~1)
                        let h = max(2, Int(abs(naturalSize.height).rounded()) & ~1)
                        videoReaderOutput = AVAssetReaderTrackOutput(
                            track: videoTrack,
                            outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange]
                        )
                        videoWriterInput = AVAssetWriterInput(
                            mediaType: .video,
                            outputSettings: [
                                AVVideoCodecKey: AVVideoCodecType.h264,
                                AVVideoWidthKey: w,
                                AVVideoHeightKey: h,
                                AVVideoCompressionPropertiesKey: [
                                    AVVideoAverageBitRateKey: 12_000_000,
                                    AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
                                ],
                            ]
                        )
                    } else {
                        videoReaderOutput = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: nil)
                        videoWriterInput = AVAssetWriterInput(mediaType: .video, outputSettings: nil)
                    }
                    videoReaderOutput.alwaysCopiesSampleData = false
                    videoWriterInput.expectsMediaDataInRealTime = false
                    videoWriterInput.transform = transform

                    guard reader.canAdd(videoReaderOutput), writer.canAdd(videoWriterInput) else {
                        throw CompanionError.exportFailed("Cannot configure MP4 video track")
                    }
                    reader.add(videoReaderOutput)
                    writer.add(videoWriterInput)

                    var audioReaderOutput: AVAssetReaderTrackOutput?
                    var audioWriterInput: AVAssetWriterInput?
                    if let audioTrack {
                        let aOut: AVAssetReaderTrackOutput
                        let aIn: AVAssetWriterInput
                        if reencode {
                            aOut = AVAssetReaderTrackOutput(
                                track: audioTrack,
                                outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM]
                            )
                            aIn = AVAssetWriterInput(
                                mediaType: .audio,
                                outputSettings: [
                                    AVFormatIDKey: kAudioFormatMPEG4AAC,
                                    AVNumberOfChannelsKey: 2,
                                    AVSampleRateKey: 44_100,
                                    AVEncoderBitRateKey: 128_000,
                                ]
                            )
                        } else {
                            aOut = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: nil)
                            aIn = AVAssetWriterInput(mediaType: .audio, outputSettings: nil)
                        }
                        aOut.alwaysCopiesSampleData = false
                        aIn.expectsMediaDataInRealTime = false
                        if reader.canAdd(aOut) && writer.canAdd(aIn) {
                            reader.add(aOut)
                            writer.add(aIn)
                            audioReaderOutput = aOut
                            audioWriterInput = aIn
                        }
                    }

                    guard reader.startReading() else {
                        throw CompanionError.exportFailed(reader.error?.localizedDescription ?? "AVAssetReader failed")
                    }
                    guard writer.startWriting() else {
                        throw CompanionError.exportFailed(writer.error?.localizedDescription ?? "AVAssetWriter failed")
                    }
                    writer.startSession(atSourceTime: .zero)

                    let group = DispatchGroup()
                    let videoQueue = DispatchQueue(label: "com.livephotostudio.mp4.video")
                    var videoDone = false
                    group.enter()
                    videoWriterInput.requestMediaDataWhenReady(on: videoQueue) {
                        guard !videoDone else { return }
                        while videoWriterInput.isReadyForMoreMediaData {
                            if let sample = videoReaderOutput.copyNextSampleBuffer() {
                                if !videoWriterInput.append(sample) {
                                    videoWriterInput.markAsFinished()
                                    videoDone = true
                                    group.leave()
                                    return
                                }
                            } else {
                                videoWriterInput.markAsFinished()
                                videoDone = true
                                group.leave()
                                return
                            }
                        }
                    }

                    if let audioReaderOutput, let audioWriterInput {
                        let audioQueue = DispatchQueue(label: "com.livephotostudio.mp4.audio")
                        var audioDone = false
                        group.enter()
                        audioWriterInput.requestMediaDataWhenReady(on: audioQueue) {
                            guard !audioDone else { return }
                            while audioWriterInput.isReadyForMoreMediaData {
                                if let sample = audioReaderOutput.copyNextSampleBuffer() {
                                    if !audioWriterInput.append(sample) {
                                        audioWriterInput.markAsFinished()
                                        audioDone = true
                                        group.leave()
                                        return
                                    }
                                } else {
                                    audioWriterInput.markAsFinished()
                                    audioDone = true
                                    group.leave()
                                    return
                                }
                            }
                        }
                    }

                    group.wait()

                    if reader.status == .failed {
                        writer.cancelWriting()
                        throw CompanionError.exportFailed(reader.error?.localizedDescription ?? "MP4 reader failed")
                    }

                    let finishSem = DispatchSemaphore(value: 0)
                    writer.finishWriting { finishSem.signal() }
                    finishSem.wait()

                    guard writer.status == .completed else {
                        throw CompanionError.exportFailed(writer.error?.localizedDescription ?? "MP4 writer failed")
                    }
                    let data = try Data(contentsOf: outputURL)
                    continuation.resume(returning: data)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private static func isCleanMP4(_ data: Data) -> Bool {
        guard data.count >= 16 else { return false }
        let hdr = [UInt8](data.prefix(12))
        // Must start with `ftyp` and NOT QuickTime `qt  `.
        guard hdr[4] == 0x66, hdr[5] == 0x74, hdr[6] == 0x79, hdr[7] == 0x70 else {
            return false
        }
        let isQuickTime = hdr[8] == 0x71 && hdr[9] == 0x74 && hdr[10] == 0x20 && hdr[11] == 0x20
        return !isQuickTime
    }
}
