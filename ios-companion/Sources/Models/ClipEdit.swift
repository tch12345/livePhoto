import CoreGraphics
import Foundation
import ImageIO

/// Size and position of one video in its panel. The Rust core places it (`framing.rs`), the same as in every other app.
typealias Framing = PanelFraming

extension PanelFraming {
    /// Where the whole picture lands on the panel; y counts downwards. Zoom 1 fills the panel.
    func drawnRect(source: CGSize, panel: CGSize, staysInside: Bool) -> CGRect {
        placePicture(
            sourceWidth: source.width, sourceHeight: source.height, panelWidth: panel.width, panelHeight: panel.height,
            framing: self, staysInside: staysInside
        ).cgRect
    }

    /// The zoom that shows the whole picture.
    static func fitZoom(source: CGSize, panel: CGSize) -> Double {
        wholePictureZoom(sourceWidth: source.width, sourceHeight: source.height, panelWidth: panel.width, panelHeight: panel.height)
    }

    /// Kept to the allowed sizes. Near zoom 1 it snaps to it, because a finger rarely finds it.
    func limited(source: CGSize, panel: CGSize, inCollage: Bool) -> Framing {
        func limited(_ framing: Framing) -> Framing {
            limitedFraming(
                framing: framing, sourceWidth: source.width, sourceHeight: source.height,
                panelWidth: panel.width, panelHeight: panel.height, inCollage: inCollage
            )
        }
        var next = self
        next.zoom = limited(self).zoom
        if abs(next.zoom - 1) < (inCollage ? 0.005 : 0.015) { next.zoom = 1 }
        return limited(next)
    }
}

extension PixelRect {
    var cgRect: CGRect { CGRect(x: x, y: y, width: width, height: height) }
}

/// Everything the user can change about the picture and its motion. The same choices as in the desktop app.
struct ClipEdit: Equatable, Sendable {
    static let limits = editLimits()
    /// Size of a framed video or a collage: the shape of the iPhone screen.
    static let canvas = CGSize(width: Int(limits.canvasWidth), height: Int(limits.canvasHeight))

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

    /// What a newly opened video starts with. Small videos get a motion curve, because the Lock Screen refuses most of
    /// them without one.
    static func starting(width: Int, height: Int) -> ClipEdit {
        var edit = ClipEdit()
        if enlargedSize(width: Int32(width), height: Int32(height)) != nil { edit.settle = limits.smoothStrength }
        return edit
    }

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

    /// How a clip of this length with its main frame at `cover` runs. The core counts the rest: see `timedClip`.
    func timing(duration: Double, cover: Double = 0) -> ClipTiming {
        ClipTiming(duration: duration, cover: cover, curve: curve, strength: settle, wakeFit: wakeFit, wakeTargetSec: wakeTargetSec)
    }

    func choices(keepsOriginal: Bool) -> ExportChoices {
        ExportChoices(
            keepOriginal: keepsOriginal, edited: isEdited, framed: isFramed, changesSpeed: changesSpeed,
            wakeFit: wakeFit, wakeTargetSec: wakeTargetSec
        )
    }

    /// Where the videos go, from top to bottom or left to right.
    var panelRects: [CGRect] {
        placePanels(count: Int32(panels.count), layout: columns ? .columns : .rows).map(\.cgRect)
    }
}
