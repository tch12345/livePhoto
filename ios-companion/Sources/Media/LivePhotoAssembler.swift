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
    private let codec: any MotionPhotoCoding
    private let engine = VideoStudioEngine()

    init(codec: any MotionPhotoCoding = MotionPhotoCodec()) {
        self.codec = codec
    }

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
        let uploaded = try Data(contentsOf: uploadedFileURL)
        let videoURL = directory.appendingPathComponent("source.mp4")
        var photo: Data?
        var coverSec = -1.0
        if codec.looksLikeISOVideo(uploaded) {
            // Also support direct video uploads from Android Chrome (`video/*`).
            try uploaded.write(to: videoURL, options: .atomic)
        } else {
            let parsed = try codec.parse(uploaded)
            try parsed.mp4Data.write(to: videoURL, options: .atomic)
            photo = parsed.jpegData
            coverSec = Double(parsed.presentationTimestampUs) / 1_000_000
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

        let clip = LockScreenClip(total: total, cover: coverSec, fps: meta.fps)
        var edit = ClipEdit()
        edit.settle = SmoothMotion.strength
        return try await engine.makePair(
            from: videoURL, startSec: clip.start, durationSec: clip.length, keyframeSec: clip.cover,
            losslessPassthrough: false, edit: edit,
            autoAdjustSize: WallpaperReadiness.lockScreenSize(width: meta.width, height: meta.height),
            targetFPS: WallpaperReadiness.lockScreenFPS(meta.fps), stagingDir: directory
        )
    }
}
