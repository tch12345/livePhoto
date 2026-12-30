@preconcurrency import AVFoundation
import Foundation
import Photos

// MARK: - Protocol

/// Contract for assembling an Android Motion Photo or video into a native iOS Live Photo in Photos.
protocol LivePhotoAssembling: Sendable {
    func importAndroidUploadAsLivePhoto(
        uploadedFileURL: URL,
        originalFilename: String,
        fitsLockScreen: Bool
    ) async throws -> ImportedLivePhotoResult
}

// MARK: - Implementation

/// Turns an Android Motion Photo (`.jpg`) or a short video into a Live Photo and saves it to Photos.
/// The files are written by `VideoStudioEngine`, so they follow the same rules as the ones made in the Studio.
struct LivePhotoAssembler: LivePhotoAssembling {
    private let engine = VideoStudioEngine()

    func importAndroidUploadAsLivePhoto(
        uploadedFileURL: URL,
        originalFilename: String,
        fitsLockScreen: Bool
    ) async throws -> ImportedLivePhotoResult {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-android-in-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let made = try await makeLivePhoto(from: uploadedFileURL, fitsLockScreen: fitsLockScreen, in: tempDir)

        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            throw CompanionError.writeFailed(L10n.tr("error.photosAddDenied"))
        }
        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            request.addResource(with: .photo, fileURL: made.photoURL, options: nil)
            request.addResource(with: .pairedVideo, fileURL: made.videoURL, options: nil)
        }

        let cleanTitle = (originalFilename as NSString).deletingPathExtension
        return ImportedLivePhotoResult(
            previewJPEGData: made.previewJPEGData,
            title: cleanTitle.isEmpty ? "Android Motion Photo" : cleanTitle,
            durationSec: made.durationSec,
            wallpaperReady: made.wallpaperReady
        )
    }

    /// With `fitsLockScreen` the video gets a size, length, frame rate and motion the Lock Screen accepts, and the photo is a
    /// frame of it: iOS refuses a photo that looks different from the movie, as the camera's own photo does.
    /// Without it the photo and the video are kept as they are.
    func makeLivePhoto(from uploadedFileURL: URL, fitsLockScreen: Bool, in directory: URL) async throws -> PairedLivePhoto {
        let videoURL = directory.appendingPathComponent("source.mp4")
        let photoURL = directory.appendingPathComponent("source.jpg")
        var photo: URL?
        var coverSec = -1.0
        do {
            let found = try splitMotionPhoto(path: uploadedFileURL.path, photoPath: photoURL.path, videoPath: videoURL.path)
            photo = photoURL
            coverSec = Double(found.presentationTimestampUs) / 1_000_000
        } catch PhotoFileError.NotAJpeg {
            // Also support direct video uploads from Android Chrome (`video/*`).
            try FileManager.default.copyItem(at: uploadedFileURL, to: videoURL)
        } catch let error as PhotoFileError {
            throw CompanionError(error)
        }

        let meta = try await engine.probeVideo(url: videoURL)
        let total = meta.durationSec
        if coverSec < 0 { coverSec = total * (photo == nil ? 0.75 : 0.5) }
        coverSec = min(coverSec, max(0, total - 0.05))
        guard fitsLockScreen else {
            return try await engine.makePair(
                from: videoURL, startSec: 0, durationSec: total, keyframeSec: coverSec,
                losslessPassthrough: true, edit: ClipEdit(), photo: photo,
                autoAdjustSize: nil, targetFPS: nil, stagingDir: directory
            )
        }

        let clip = receivedClip(total: total, cover: coverSec, fps: meta.fps)
        let needed = neededAdaptation(video: meta.facts())
        var edit = ClipEdit()
        edit.settle = ClipEdit.limits.smoothStrength
        return try await engine.makePair(
            from: videoURL, startSec: clip.start, durationSec: clip.length, keyframeSec: clip.cover,
            losslessPassthrough: false, edit: edit,
            autoAdjustSize: needed.size.map(PixelSize.init), targetFPS: needed.fps, stagingDir: directory
        )
    }
}
