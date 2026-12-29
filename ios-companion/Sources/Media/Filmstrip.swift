@preconcurrency import AVFoundation
import UIKit

/// Small pictures of a whole video, spread evenly, for the bar below the trimmer.
enum Filmstrip {
    static let count = 10

    /// Hands out one picture at a time. Ends early when the task is cancelled; a picture that cannot be read is skipped.
    static func read(_ url: URL, durationSec: Double, onPicture: @MainActor (Int, UIImage) -> Void) async {
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: 160, height: 160)
        // Any frame nearby will do, which is much faster than an exact one.
        let slot = durationSec / Double(count)
        generator.requestedTimeToleranceBefore = CMTime(seconds: slot / 2, preferredTimescale: 600)
        generator.requestedTimeToleranceAfter = CMTime(seconds: slot / 2, preferredTimescale: 600)
        for index in 0..<count {
            guard !Task.isCancelled else { return }
            let time = CMTime(seconds: slot * (Double(index) + 0.5), preferredTimescale: 600)
            guard let picture = try? await generator.image(at: time).image, !Task.isCancelled else { continue }
            await onPicture(index, UIImage(cgImage: picture))
        }
    }
}
