@preconcurrency import AVFoundation
import CoreMedia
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

        // 3. Remux .MOV -> clean ISO .MP4 (stripping Apple-only mdta tracks via AVMutableComposition + Passthrough).
        let mp4URL = outputDir.appendingPathComponent("paired-\(UUID().uuidString).mp4")
        let videoData: Data
        if let remuxed = try? await remuxMovToCleanMP4(movAsset: movAsset, outputURL: mp4URL), remuxed.count >= 16 {
            videoData = remuxed
            try? FileManager.default.removeItem(at: mp4URL)
        } else {
            // Fallback to raw .mov bytes if passthrough MP4 export fails.
            videoData = try Data(contentsOf: movURL)
        }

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
        if FileManager.default.fileExists(atPath: outputURL.path) {
            try FileManager.default.removeItem(at: outputURL)
        }

        // Compose ONLY video + audio tracks so Apple-only `mdta` metadata tracks do not block `.mp4` passthrough.
        let composition = AVMutableComposition()
        let assetDuration = try await movAsset.load(.duration)
        guard CMTimeGetSeconds(assetDuration).isFinite, CMTimeGetSeconds(assetDuration) > 0.05 else {
            throw CompanionError.invalidMedia("Live Photo video duration is invalid")
        }
        let fullRange = CMTimeRange(start: .zero, duration: assetDuration)

        let videoTracks = try await movAsset.loadTracks(withMediaType: .video)
        guard let srcVideo = videoTracks.first else {
            throw CompanionError.invalidMedia("No video track in Live Photo")
        }
        let videoTransform = try await srcVideo.load(.preferredTransform)

        guard let compVideo = composition.addMutableTrack(
            withMediaType: .video,
            preferredTrackID: kCMPersistentTrackID_Invalid
        ) else {
            throw CompanionError.exportFailed("Could not create video composition track")
        }
        try compVideo.insertTimeRange(fullRange, of: srcVideo, at: .zero)
        compVideo.preferredTransform = videoTransform

        if let audioTracks = try? await movAsset.loadTracks(withMediaType: .audio),
           let srcAudio = audioTracks.first,
           let compAudio = composition.addMutableTrack(
               withMediaType: .audio,
               preferredTrackID: kCMPersistentTrackID_Invalid
           ) {
            try? compAudio.insertTimeRange(fullRange, of: srcAudio, at: .zero)
        }

        guard let exporter = AVAssetExportSession(asset: composition, presetName: AVAssetExportPresetPassthrough) else {
            throw CompanionError.exportFailed("Passthrough export session unavailable")
        }
        exporter.outputURL = outputURL
        exporter.outputFileType = .mp4
        exporter.shouldOptimizeForNetworkUse = true

        await exporter.export()
        guard exporter.status == .completed else {
            throw CompanionError.exportFailed(exporter.error?.localizedDescription ?? "MP4 export failed")
        }
        let mp4Data = try Data(contentsOf: outputURL)
        guard codec.looksLikeISOVideo(mp4Data) else {
            throw CompanionError.exportFailed("Exported MP4 header invalid")
        }
        return mp4Data
    }
}
