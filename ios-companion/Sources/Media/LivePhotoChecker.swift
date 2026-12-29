@preconcurrency import AVFoundation
import Foundation
import ImageIO
import PhotosUI

/// Reads a finished Live Photo and judges whether it can move on the Lock Screen. Nothing is changed or saved.
enum LivePhotoChecker {
    /// Copies the two files of the picked Live Photo into a temporary folder and checks them there.
    static func check(_ picked: NSItemProvider) async throws -> WallpaperReadinessReport {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("lp-check-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }

        let livePhoto: PHLivePhoto = try await withCheckedThrowingContinuation { continuation in
            picked.loadObject(ofClass: PHLivePhoto.self) { object, error in
                if let livePhoto = object as? PHLivePhoto {
                    continuation.resume(returning: livePhoto)
                } else {
                    continuation.resume(throwing: error ?? CompanionError.photoLibrary(L10n.tr("error.notLivePhoto")))
                }
            }
        }
        let resources = PHAssetResource.assetResources(for: livePhoto)
        guard let photo = resources.first(where: { $0.type == .photo }),
              let movie = resources.first(where: { $0.type == .pairedVideo }) else {
            throw CompanionError.photoLibrary(L10n.tr("error.notLivePhoto"))
        }
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        let photoURL = folder.appendingPathComponent("photo").appendingPathExtension((photo.originalFilename as NSString).pathExtension)
        let movieURL = folder.appendingPathComponent("movie.mov")
        let exporter = LivePhotoExporter()
        try await exporter.writeAssetResource(photo, to: photoURL, options: options)
        try await exporter.writeAssetResource(movie, to: movieURL, options: options)
        return try await check(photoURL: photoURL, movieURL: movieURL)
    }

    static func check(photoURL: URL, movieURL: URL) async throws -> WallpaperReadinessReport {
        let meta = try await VideoStudioEngine().probeVideo(url: movieURL)
        let movie = AVURLAsset(url: movieURL)
        guard let video = try await movie.loadTracks(withMediaType: .video).first else {
            throw CompanionError.invalidMedia(L10n.tr("error.noVideoTrack"))
        }

        var described = Set<String>()
        var stillRange: CMTimeRange?
        for track in try await movie.loadTracks(withMediaType: .metadata) {
            let ids = try await track.load(.formatDescriptions).flatMap { CMMetadataFormatDescriptionGetIdentifiers($0) as? [String] ?? [] }
            described.formUnion(ids)
            if ids.contains(LockScreenMetadata.stillImageTimeIdentifier) {
                stillRange = try await track.load(.segments).first { !$0.isEmpty }?.timeMapping.target
            }
        }
        let hasLockScreenData = described.isSuperset(of: [
            LockScreenMetadata.stillImageTimeIdentifier,
            LockScreenMetadata.stillImageTransformIdentifier,
            LockScreenMetadata.livePhotoInfoIdentifier,
        ])

        let duration = try await movie.load(.duration)
        let frames = try LockScreenMetadata.collectFrameTimes(
            of: video, in: movie, timeRange: CMTimeRange(start: .zero, duration: duration)
        ).map(\.start)
        guard !frames.isEmpty else { throw CompanionError.invalidMedia(L10n.tr("error.noVideoFrames")) }

        let movieID = AVMetadataItem.metadataItems(
            from: try await movie.load(.metadata), filteredByIdentifier: .quickTimeMetadataContentIdentifier
        ).first
        let wantedID = try await movieID?.load(.stringValue)
        let photoID = assetID(of: photoURL)

        let report = WallpaperReadiness.evaluateFinished(
            meta: meta, stillSec: stillRange?.start.seconds, place: place(of: stillRange, among: frames),
            hasLockScreenData: hasLockScreenData,
            hasSameID: wantedID != nil && wantedID?.caseInsensitiveCompare(photoID ?? "") == .orderedSame
        )
        // A movie that cannot be measured is judged by the other checks.
        guard let reading = try? await MotionMeter.measure(url: movieURL, startSec: 0, durationSec: meta.durationSec) else {
            try Task.checkCancellation()
            return report
        }
        return report.adding(reading.motion, repaired: false)
    }

    static func place(of still: CMTimeRange?, among frames: [CMTime]) -> WallpaperReadiness.StillPlace {
        guard let still, still.start.isNumeric else { return .missing }
        let range = CMTimeRange(start: still.start, duration: max(still.duration, CMTime(value: 1, timescale: 600)))
        if frames.contains(where: { CMTimeRangeContainsTime(range, time: $0) }) { return .onFrame }
        let nearest = frames.map { abs(($0 - still.start).seconds) }.min() ?? 1
        return nearest > 0.001 ? .betweenFrames : .late
    }

    /// The ID that ties a photo to its movie, from Apple's own part of the EXIF data.
    private static func assetID(of photoURL: URL) -> String? {
        guard let source = CGImageSourceCreateWithURL(photoURL as CFURL, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let maker = properties[kCGImagePropertyMakerAppleDictionary] as? [String: Any] else { return nil }
        return maker["17"] as? String
    }
}
