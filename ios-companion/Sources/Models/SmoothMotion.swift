import Foundation

/// Slowing into the cover frame, so the iPhone can build its Lock Screen slow motion.
/// Measured with Apple's analyzer on an iPhone, see "Asking the iPhone" in `.agents/rules/3-traps.md`.
enum SmoothMotion {
    /// 0 is the normal speed, 1 stops completely at the cover.
    static let strength = 0.4
    static let frameRate = 60.0
    /// A shaky 360×480 clip failed at its own size even when slowed, and passed at 720×960.
    static let smallestLongSide = 960

    /// The enlarged size for a video that is too small, or nil when it is large enough.
    static func enlargedSize(width: Int, height: Int) -> PixelSize? {
        let longSide = max(width, height)
        guard width > 0, height > 0, longSide < smallestLongSide else { return nil }
        let scale = Double(smallestLongSide) / Double(longSide)
        func even(_ side: Int) -> Int { max(2, Int((Double(side) * scale / 2.0).rounded()) * 2) }
        return PixelSize(width: even(width), height: even(height))
    }
}

/// Maps output time to source time. The cover, the length and the sound stay in place.
/// The same curve as `SettleCurve` in `crates/macos-bridge/swift/WallpaperEdit.swift`.
struct SettleCurve {
    let duration: Double
    let cover: Double
    let strength: Double

    func sourceTime(_ time: Double) -> Double {
        if time <= cover {
            guard cover > 0 else { return 0 }
            let x = max(0, time / cover)
            return cover * ((1 - strength) * x + strength * (1 - (1 - x) * (1 - x)))
        }
        let rest = duration - cover
        guard rest > 0 else { return duration }
        let x = min(1, (time - cover) / rest)
        return cover + rest * ((1 - strength) * x + strength * x * x)
    }
}
