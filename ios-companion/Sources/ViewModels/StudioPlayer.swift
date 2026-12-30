import AVFoundation
import SwiftUI

/// Plays the clip on the stage. On the Lock Screen it wakes from black, moves with the chosen curve up to the
/// main frame and fades onto it. iOS adds its own animation to the real wallpaper, which no app can copy.
@MainActor
final class StudioPlayer: ObservableObject {
    struct Scene {
        let url: URL
        /// Where the clip begins in the file.
        let startSec: Double
        let pace: PreviewPace
        let wakes: Bool
        /// The file shows the whole phone screen, not only the main video.
        var isWholeScreen = false
    }

    @Published private(set) var isPlaying = false
    /// The video covers the still picture.
    @Published private(set) var showsVideo = false
    @Published private(set) var shade = 0.0
    /// The moment of the clip that is on screen, for the dot on the curve.
    @Published private(set) var clipTime: Double?
    @Published private(set) var isWholeScreen = false
    @Published var loops = false
    let player: AVPlayer = {
        let player = AVPlayer()
        player.isMuted = true
        player.automaticallyWaitsToMinimizeStalling = false
        return player
    }()

    private var task: Task<Void, Never>?

    /// Starts from the beginning. An older playback ends first, so two never overlap.
    func play(_ scene: Scene) {
        stop()
        isPlaying = true
        isWholeScreen = scene.isWholeScreen
        task = Task { [weak self] in
            if let item = try? await Self.item(for: scene), !Task.isCancelled {
                self?.player.replaceCurrentItem(with: item)
                repeat {
                    await self?.playOnce(scene)
                    if self?.loops == true { try? await Task.sleep(nanoseconds: 700_000_000) }
                } while !Task.isCancelled && self?.loops == true
            }
            if !Task.isCancelled { self?.isPlaying = false }
        }
    }

    func stop() {
        task?.cancel()
        task = nil
        player.pause()
        if isPlaying { isPlaying = false }
        if showsVideo { showsVideo = false }
        if shade != 0 { shade = 0 }
        if clipTime != nil { clipTime = nil }
    }

    /// Lets go of the file, before it is removed.
    func unload() {
        stop()
        player.replaceCurrentItem(with: nil)
    }

    /// The movie, stretched so that it has the right speed everywhere when it is played at the normal one.
    private static func item(for scene: Scene) async throws -> AVPlayerItem {
        let asset = AVURLAsset(url: scene.url)
        let movie = AVMutableComposition()
        guard let source = try await asset.loadTracks(withMediaType: .video).first,
              let track = movie.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid) else {
            throw CompanionError.invalidMedia(L10n.tr("error.noVideoTrack"))
        }
        track.preferredTransform = try await source.load(.preferredTransform)
        let end = try await source.load(.timeRange).end
        func time(_ seconds: Double) -> CMTime { CMTime(seconds: seconds, preferredTimescale: 60000) }
        for (step, next) in zip(scene.pace.steps, scene.pace.steps.dropFirst()) {
            let from = time(scene.startSec + step.source), to = min(time(scene.startSec + next.source), end)
            guard to > from else { continue }
            let part = CMTimeRange(start: from, end: to), at = track.timeRange.end.isNumeric ? track.timeRange.end : .zero
            try track.insertTimeRange(part, of: source, at: at)
            track.scaleTimeRange(CMTimeRange(start: at, duration: part.duration), toDuration: time(next.shown - step.shown))
        }
        return AVPlayerItem(asset: movie)
    }

    private func playOnce(_ scene: Scene) async {
        for _ in 0..<150 where player.currentItem?.status == .unknown && !Task.isCancelled {
            try? await Task.sleep(nanoseconds: 20_000_000)
        }
        guard !Task.isCancelled, let item = player.currentItem, item.status == .readyToPlay else { return }
        await player.seek(to: .zero, toleranceBefore: .zero, toleranceAfter: .zero)
        guard !Task.isCancelled else { return }

        clipTime = scene.pace.clipTime(at: 0)
        if scene.wakes { shade = 1 }
        showsVideo = true
        if scene.wakes {
            try? await Task.sleep(nanoseconds: 20_000_000) // black is drawn before it fades
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.16)) { shade = 0 }
            try? await Task.sleep(nanoseconds: 160_000_000)
            guard !Task.isCancelled else { return }
        }

        let length = item.duration.isNumeric ? item.duration.seconds : scene.pace.length
        let deadline = Date().addingTimeInterval(length * 3 + 2)
        player.play()
        while !Task.isCancelled, Date() < deadline {
            let shown = player.currentTime().seconds
            clipTime = scene.pace.clipTime(at: shown)
            if shown >= length - 0.008 { break }
            try? await Task.sleep(nanoseconds: 33_000_000)
        }
        guard !Task.isCancelled else { return }
        player.pause()
        guard scene.wakes else { return }
        withAnimation(.easeInOut(duration: 0.2)) { showsVideo = false }
        try? await Task.sleep(nanoseconds: 220_000_000)
    }
}
