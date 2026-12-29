import Foundation
import Photos

/// Adds a finished pair to the Photos library, with the date and place of the video when they are kept.
enum PhotosSaver {
    static func add(photoURL: URL, videoURL: URL, info: SourceInfo) async throws {
        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            throw CompanionError.photoLibrary(L10n.tr("error.photosAddDenied"))
        }
        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            if let moment = info.moment { request.creationDate = moment.date }
            if let location = info.libraryLocation { request.location = location }
            request.addResource(with: .photo, fileURL: photoURL, options: nil)
            request.addResource(with: .pairedVideo, fileURL: videoURL, options: nil)
        }
    }
}
