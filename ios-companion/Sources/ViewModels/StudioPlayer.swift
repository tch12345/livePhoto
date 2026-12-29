import AVFoundation
import SwiftUI

/// Plays the clip on the stage. On the Lock Screen it wakes from black, moves with the chosen curve up to the
/// main frame and fades onto it. iOS adds its own animation to the real wallpaper, which no app can copy.
@MainActor
final class StudioPlayer: ObservableObject {
    struct Scene {
        /// The main video first.
        let urls: [URL]
        let startSec: Double
        let curve: SettleCurve
        var timeScale: Double = 1.0
        var wakeStartSec: Double = 0.0
        var lockWindowSec: Double = 0.5
        let wakes: Bool
    }

    @Published private(set) var isPlaying = false
    /// The videos cover the still picture.
    @Published private(set) var showsVideo = false
    @Published private(set) var shade = 0.0
    /// The moment of the clip that is on screen, for the dot on the curve.
    @Published private(set) var clipTime: Double?
    @Published var loops = false
    private(set) var players: [AVPlayer] = []

    private var urls: [URL] = []
    private var task: Task<Void, Never>?

    /// Starts from the beginning. An older playback ends first, so two never overlap.
    func play(_ scene: Scene) {
        stop()
        isPlaying = true
        task = Task { [weak self] in
            repeat {
                await self?.playOnce(scene)
                if self?.loops == true { try? await Task.sleep(nanoseconds: 700_000_000) }
            } while !Task.isCancelled && self?.loops == true
            if !Task.isCancelled { self?.isPlaying = false }
        }
    }

    func stop() {
        task?.cancel()
        task = nil
        players.forEach { $0.pause() }
        if isPlaying { isPlaying = false }
        if showsVideo { showsVideo = false }
        if shade != 0 { shade = 0 }
        if clipTime != nil { clipTime = nil }
    }

    /// Lets go of the files, before they are removed.
    func unload() {
        stop()
        players = []
        urls = []
    }

    private func playOnce(_ scene: Scene) async {
        if urls != scene.urls {
            urls = scene.urls
            players = scene.urls.map { url in
                let player = AVPlayer(url: url)
                player.isMuted = true
                player.actionAtItemEnd = .pause
                player.automaticallyWaitsToMinimizeStalling = false
                return player
            }
        }
        guard let main = players.first else { return }
        for _ in 0..<150 where players.contains(where: { $0.currentItem?.status == .unknown }) {
            try? await Task.sleep(nanoseconds: 20_000_000)
        }
        guard !Task.isCancelled, players.allSatisfy({ $0.currentItem?.status == .readyToPlay }) else { return }
        let wakeOffset = scene.wakes ? scene.wakeStartSec : 0
        for (index, player) in players.enumerated() {
            let start = (index == 0 ? scene.startSec : 0) + wakeOffset
            await player.seek(to: CMTime(seconds: start, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
            guard !Task.isCancelled else { return }
        }

        let end = scene.wakes ? scene.curve.cover : scene.curve.duration
        clipTime = wakeOffset
        if scene.wakes { shade = 1 }
        showsVideo = true
        if scene.wakes {
            try? await Task.sleep(nanoseconds: 20_000_000) // black is drawn before it fades
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: 0.16)) { shade = 0 }
            try? await Task.sleep(nanoseconds: 160_000_000)
            guard !Task.isCancelled else { return }
        }

        let deadline = Date().addingTimeInterval(scene.curve.duration * 3 + 2)
        while !Task.isCancelled, Date() < deadline {
            let shown = main.currentTime().seconds - scene.startSec
            // The last frame of a video ends a little before its length.
            if shown >= end - 0.008 || main.timeControlStatus == .paused && shown > end - 0.15 { break }
            let speed: Float
            if scene.wakes {
                let win = max(0.05, scene.lockWindowSec)
                let u = min(1, max(0, (shown - wakeOffset) / win))
                let baseRate = win / 1.15
                let iosEase = 1.3 - 0.85 * u
                let curveFactor = scene.curve.strength > 0.001 ? scene.curve.speed(at: shown) : 1.0
                speed = Float(min(4.0, max(0.12, baseRate * iosEase * curveFactor)))
            } else {
                speed = Float(min(4.0, max(0.1, scene.curve.speed(at: shown) * scene.timeScale)))
            }
            for (index, player) in players.enumerated() {
                if index > 0, let length = player.currentItem?.duration, length.isNumeric, player.currentTime() >= length {
                    await player.seek(to: .zero, toleranceBefore: .zero, toleranceAfter: .zero)
                }
                if abs(player.rate - speed) > 0.01 { player.rate = speed }
            }
            clipTime = scene.curve.outputTime(of: shown)
            try? await Task.sleep(nanoseconds: 16_000_000)
        }
        guard !Task.isCancelled else { return }
        players.forEach { $0.pause() }
        clipTime = end
        guard scene.wakes else { return }
        withAnimation(.easeInOut(duration: 0.2)) { showsVideo = false }
        try? await Task.sleep(nanoseconds: 220_000_000)
    }
}
