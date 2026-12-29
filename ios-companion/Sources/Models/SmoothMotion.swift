import Foundation

/// Slowing into the cover frame, so the iPhone can build its Lock Screen slow motion.
/// Measured with Apple's analyzer on an iPhone, see "Asking the iPhone" in `.agents/rules/3-traps.md`.
enum SmoothMotion {
    /// 0 is the normal speed, 1 stops completely at the cover.
    static let strength = 0.4
    static let frameRate = 60.0
    /// A shaky 360×480 clip failed at its own size even when slowed, and passed at 720×960.
    static let smallestLongSide = 960

    /// Small videos start with a motion curve, because the Lock Screen refuses most of them without one.
    static func startingStrength(width: Int, height: Int) -> Double {
        enlargedSize(width: width, height: height) == nil ? 0 : strength
    }

    /// The enlarged size for a video that is too small, or nil when it is large enough.
    static func enlargedSize(width: Int, height: Int) -> PixelSize? {
        let longSide = max(width, height)
        guard width > 0, height > 0, longSide < smallestLongSide else { return nil }
        let scale = Double(smallestLongSide) / Double(longSide)
        func even(_ side: Int) -> Int { max(2, Int((Double(side) * scale / 2.0).rounded()) * 2) }
        return PixelSize(width: even(width), height: even(height))
    }
}
