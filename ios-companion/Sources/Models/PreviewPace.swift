import Foundation

/// Which moment of a movie is on screen when, while the preview plays. The speed changes all the time, and a player that
/// gets a new speed for every picture stops for up to a quarter of a second. So `StudioPlayer` stretches the movie itself.
struct PreviewPace: Equatable, Sendable {
    struct Step: Equatable, Sendable {
        /// Seconds since the playback began.
        let shown: Double
        /// Seconds of the played movie.
        let source: Double
        /// Seconds of the clip, for the dot on the curve.
        let clip: Double
    }

    let steps: [Step]
    var length: Double { steps.last?.shown ?? 0 }

    /// A Lock Screen wakes this long.
    static let wakeSec = 1.15

    /// The whole clip, or with `wakes` only what the Lock Screen shows: `window` seconds that slow down into the cover.
    /// `timeScale` is how much a longer clip is condensed. The times of `timing` are those of the source.
    init(timing: ClipTiming, timeScale: Double = 1, wakes: Bool, window: Double) {
        let length = wakes ? Self.wakeSec : timing.duration / max(1, timeScale)
        let count = max(1, Int((length * 20).rounded(.up)))
        let shares = (0...count).map { Double($0) / Double(count) }
        let clips = shares.map { share -> Double in
            if wakes {
                // Fast at first and half as fast at the end, like the animation of iOS.
                let eased = (1.3 * share - 0.425 * share * share) / 0.875
                return timing.cover - min(window, timing.cover) * (1 - eased)
            }
            return timing.duration * share
        }
        let sources = sourceMoments(timing: timing, times: clips)
        steps = shares.indices.map { Step(shown: length * shares[$0], source: sources[$0], clip: clips[$0]) }
    }

    /// The moment of the clip that is on screen.
    func clipTime(at shown: Double) -> Double {
        guard let next = steps.firstIndex(where: { $0.shown >= shown }), next > 0 else {
            return (shown <= 0 ? steps.first : steps.last)?.clip ?? 0
        }
        let (a, b) = (steps[next - 1], steps[next])
        return a.clip + (b.clip - a.clip) * (shown - a.shown) / (b.shown - a.shown)
    }
}
