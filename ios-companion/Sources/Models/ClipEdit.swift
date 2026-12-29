import CoreGraphics
import Foundation
import ImageIO

/// How the speed changes on the way into the cover frame. The same maths as `MotionCurve` in
/// `crates/livephoto-core/src/wallpaper.rs`; both are tested against `spec/adjustments.json`.
enum MotionCurve: String, CaseIterable, Sendable {
    case easeOut = "ease_out"
    case easeIn = "ease_in"
    case easeInOut = "ease_in_out"

    /// The share of the way shown after a share of the time.
    func progress(_ strength: Double, _ share: Double) -> Double {
        let x = max(0, min(share, 1))
        switch self {
        case .easeOut: return (1 + strength) * x - strength * x * x
        case .easeIn: return (1 - strength) * x + strength * x * x
        case .easeInOut:
            return x < 0.5
                ? MotionCurve.easeIn.progress(strength, 2 * x) / 2
                : 0.5 + MotionCurve.easeOut.progress(strength, 2 * x - 1) / 2
        }
    }

    /// Starts behind the cover at the speed this one ends with.
    var afterCover: MotionCurve {
        switch self {
        case .easeOut: return .easeIn
        case .easeIn: return .easeOut
        case .easeInOut: return .easeInOut
        }
    }
}

/// Maps output time to source time. The cover, the length and the sound stay in place.
struct SettleCurve {
    let duration: Double
    let cover: Double
    let strength: Double
    var curve = MotionCurve.easeOut

    func sourceTime(_ time: Double) -> Double {
        if time <= cover {
            return cover > 0 ? cover * curve.progress(strength, time / cover) : 0
        }
        let rest = duration - cover
        guard rest > 0 else { return duration }
        return cover + rest * curve.afterCover.progress(strength, (time - cover) / rest)
    }

    /// The moment of the clip at which `source` is shown. The curve only rises, so halving finds it.
    func outputTime(of source: Double) -> Double {
        var (low, high) = (0.0, max(0, duration))
        for _ in 0..<24 {
            let middle = (low + high) / 2
            if sourceTime(middle) < source { low = middle } else { high = middle }
        }
        return (low + high) / 2
    }

    /// Playback speed while `source` is on screen.
    func speed(at source: Double) -> Double {
        let step = 0.004
        let time = min(max(outputTime(of: source), step), max(step, duration - step))
        return min(4, max(0.1, (sourceTime(time + step) - sourceTime(time - step)) / (2 * step)))
    }
}

/// Size and position of one video in its panel. The offset is a share of the panel, positive is right and down.
struct Framing: Equatable, Sendable {
    var zoom = 1.0
    var offsetX = 0.0
    var offsetY = 0.0
    /// Optional resting/cover frame (seconds in this video) shown at the Live Photo's `still-image-time`.
    var coverSec: Double? = nil

    static let maxZoom = 3.0

    /// Where the whole picture lands on the panel; y counts downwards. Zoom 1 fills the panel.
    func drawnRect(source: CGSize, panel: CGSize, staysInside: Bool) -> CGRect {
        guard source.width > 0, source.height > 0 else { return CGRect(origin: .zero, size: panel) }
        let scale = max(panel.width / source.width, panel.height / source.height) * zoom
        let size = CGSize(width: source.width * scale, height: source.height * scale)
        var (dx, dy) = (offsetX * panel.width, offsetY * panel.height)
        if staysInside {
            let roomX = abs(size.width - panel.width) / 2, roomY = abs(size.height - panel.height) / 2
            dx = min(max(dx, -roomX), roomX)
            dy = min(max(dy, -roomY), roomY)
        }
        return CGRect(
            x: (panel.width - size.width) / 2 + dx, y: (panel.height - size.height) / 2 + dy,
            width: size.width, height: size.height
        )
    }

    /// The zoom that shows the whole picture.
    static func fitZoom(source: CGSize, panel: CGSize) -> Double {
        let (across, down) = (panel.width / source.width, panel.height / source.height)
        return Double(min(across, down) / max(across, down))
    }

    /// Kept to the allowed sizes. The picture cannot leave the panel, and in a collage it always fills it.
    func limited(source: CGSize, panel: CGSize, inCollage: Bool) -> Framing {
        guard source.width > 0, source.height > 0 else { return Framing() }
        var next = self
        next.zoom = min(Self.maxZoom, max(inCollage ? 1 : Self.fitZoom(source: source, panel: panel) / 2, zoom))
        if abs(next.zoom - 1) < (inCollage ? 0.005 : 0.015) { next.zoom = 1 }
        let size = next.drawnRect(source: source, panel: panel, staysInside: false).size
        var roomX = abs(Double(size.width / panel.width) - 1) / 2, roomY = abs(Double(size.height / panel.height) - 1) / 2
        if inCollage { (roomX, roomY) = (min(1, roomX), min(1, roomY)) }
        next.offsetX = min(max(offsetX, -roomX), roomX)
        next.offsetY = min(max(offsetY, -roomY), roomY)
        if let cover = coverSec {
            next.coverSec = cover.isFinite && cover >= 0 ? cover : nil
        }
        return next
    }
}

/// How a longer clip is condensed for the iPhone Lock Screen's short wake animation.
enum WakeFit: String, CaseIterable, Sendable {
    case off
    case clip
    case wake
}

/// Everything the user can change about the picture and its motion. The same choices as in the desktop app.
struct ClipEdit: Equatable, Sendable {
    /// Size of a framed video or a collage: the shape of the iPhone screen.
    static let canvas = CGSize(width: 884, height: 1920)
    static let maxSettle = 0.8
    /// Output length when `wakeFit` condenses a longer clip into the iPhone Lock Screen wake window.
    static let wakeDurationSec = 1.5
    static let wakeDefaultTargetSec = 2.3
    static let wakeMaxTargetSec = 3.0
    static let wakeFPS = 24.0
    static let wakeWindowSec = 14.0 / 24.0

    /// One entry per video, the main one first.
    var panels = [Framing()]
    var columns = false
    var blurredBackground = true
    /// Strength of the motion curve. 0 keeps the original speed.
    var settle = 0.0
    /// How longer clips are condensed for the Lock Screen (`off`, `clip` = target length, `wake` = yellow 14-frame window).
    var wakeFit = WakeFit.off
    /// Target output duration in seconds when `wakeFit` is active (`1.5...3.0`).
    var wakeTargetSec = 2.3
    var curve = MotionCurve.easeOut
    /// The chosen direction. `direction` is the one that is used.
    var playback = Playback.forward
    /// The main video is first turned clockwise this many quarter turns, then `mirrored` left to right.
    var quarterTurns = 0
    var mirrored = false

    var isTurned: Bool { quarterTurns % 4 != 0 || mirrored }
    /// Both steps in one.
    var turn: CGImagePropertyOrientation {
        let turns: [CGImagePropertyOrientation] = mirrored
            ? [.upMirrored, .leftMirrored, .downMirrored, .rightMirrored] : [.up, .right, .down, .left]
        return turns[quarterTurns % 4]
    }

    /// The size of the main video after turning. A turned video without framing keeps this shape.
    func turnedSize(width: Int, height: Int) -> PixelSize {
        quarterTurns % 2 == 1 ? PixelSize(width: height, height: width) : PixelSize(width: width, height: height)
    }

    /// Turns what is on the screen, so a mirrored video has to turn the other way underneath.
    mutating func rotateRight(source: CGSize) {
        let showsAll = !isCollage && abs(panels[0].zoom - Framing.fitZoom(source: source, panel: Self.canvas)) < 0.01
        quarterTurns = (quarterTurns + (mirrored ? 3 : 1)) % 4
        // The other shape leaves another amount of room, and the whole video stays the whole video.
        let turned = CGSize(width: source.height, height: source.width)
        var next = Framing(zoom: panels[0].zoom, coverSec: panels[0].coverSec)
        if showsAll, next.zoom != 1 { next.zoom = Framing.fitZoom(source: turned, panel: Self.canvas) }
        panels[0] = next.limited(source: turned, panel: panelRects[0].size, inCollage: isCollage)
    }

    mutating func flip() {
        mirrored.toggle()
        if panels[0].offsetX != 0 { panels[0].offsetX *= -1 }
    }

    /// The videos of a collage always play forward.
    var direction: Playback { isCollage ? .forward : playback }
    var isCollage: Bool { panels.count > 1 }
    /// The movie is drawn on `canvas` instead of keeping its own shape.
    var isFramed: Bool { isCollage || panels[0] != Framing() }
    var changesSpeed: Bool { settle > 0.001 }
    var isEdited: Bool { isFramed || changesSpeed || wakeFit != .off || isTurned || direction != .forward }

    var clampedWakeTarget: Double { min(Self.wakeMaxTargetSec, max(Self.wakeDurationSec, wakeTargetSec)) }

    func outputDuration(for sourceDuration: Double) -> Double {
        let target = clampedWakeTarget
        switch wakeFit {
        case .off: return sourceDuration
        case .clip: return sourceDuration > target + 0.01 ? target : sourceDuration
        case .wake: return target
        }
    }

    func timeScale(for sourceDuration: Double) -> Double {
        switch wakeFit {
        case .off: return 1.0
        case .clip:
            let out = outputDuration(for: sourceDuration)
            return out > 0 ? sourceDuration / out : 1.0
        case .wake:
            return max(1.0, sourceDuration / Self.wakeWindowSec)
        }
    }

    func outputCover(for sourceDuration: Double, relCover: Double) -> Double {
        switch wakeFit {
        case .off: return min(max(0, relCover), max(0, sourceDuration))
        case .clip:
            let out = outputDuration(for: sourceDuration)
            return min(max(0, relCover / timeScale(for: sourceDuration)), max(0, out))
        case .wake:
            let totalFrames = max(36, Int((clampedWakeTarget * Self.wakeFPS).rounded()))
            let coverFrame = max(14, totalFrames - 2)
            return Double(coverFrame) / Self.wakeFPS
        }
    }

    /// Start offset in a looping collage video so that at `clipCover` seconds into the output clip,
    /// this panel lands on `coverSec` while still playing continuously for the full clip.
    static func panelStartOffset(coverSec: Double, clipCover: Double, duration: Double) -> Double {
        let dur = max(0.05, duration)
        let target = min(max(0, coverSec), max(0, dur - 0.05))
        let clip = max(0, clipCover)
        let rem = (target - clip).truncatingRemainder(dividingBy: dur)
        return rem < 0 ? rem + dur : rem
    }

    var panelRects: [CGRect] { Self.panelRects(count: panels.count, columns: columns) }

    /// Where the videos go, from top to bottom or left to right. The same sizes as in the desktop app.
    static func panelRects(count: Int, columns: Bool) -> [CGRect] {
        guard count > 1 else { return [CGRect(origin: .zero, size: canvas)] }
        let side = Int(columns ? canvas.width : canvas.height)
        let gap = max(4, Int((Double(side) * (columns ? 0.008 : 0.00625)).rounded()) / 2 * 2)
        let usable = side - gap * (count - 1)
        let panel = usable / count / 2 * 2
        let last = (usable - panel * (count - 1)) / 2 * 2
        return (0..<count).map { index in
            let place = index * (panel + gap), size = index == count - 1 ? last : panel
            return columns
                ? CGRect(x: place, y: 0, width: size, height: Int(canvas.height))
                : CGRect(x: 0, y: place, width: Int(canvas.width), height: size)
        }
    }
}
