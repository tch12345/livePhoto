@preconcurrency import AVFoundation
import Foundation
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

        let duration = try await movie.load(.duration)
        let frames = try LockScreenMetadata.collectFrameTimes(
            of: video, in: movie, timeRange: CMTimeRange(start: .zero, duration: duration)
        ).map(\.start)
        guard !frames.isEmpty else { throw CompanionError.invalidMedia(L10n.tr("error.noVideoFrames")) }

        // A movie that cannot be measured is judged by the other checks.
        let motion = try? await MotionMeter.measure(url: movieURL, startSec: 0, durationSec: meta.durationSec).motion
        try Task.checkCancellation()
        do {
            // The core reads the IDs, the date and the Lock Screen data from the files itself.
            let audit = try auditLivePhoto(
                moviePath: movieURL.path, photoPath: photoURL.path, movie: meta.facts(), frameTimes: frames.map(\.seconds), motion: motion
            )
            return WallpaperReadiness.report(on: audit, meta: meta, motion: motion)
        } catch let error as PhotoFileError {
            throw CompanionError(error)
        }
    }
}
