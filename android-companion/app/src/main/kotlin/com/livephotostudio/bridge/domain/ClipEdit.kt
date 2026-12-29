package com.livephotostudio.bridge.domain

import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Framing, collage and motion of a clip. Pure maths, the same results as the Mac, Windows and iPhone apps:
 * `AdjustmentsTest` compares it with `spec/adjustments.json`.
 */
object StudioCanvas {
    const val WIDTH = 884
    const val HEIGHT = 1920
}

/** How the speed changes on the way into the cover frame. */
enum class MotionCurve(val id: String) {
    LINEAR("linear"),
    EASE_OUT("ease_out"),
    EASE_IN("ease_in"),
    EASE_IN_OUT("ease_in_out");

    /** The share of the way shown after a share of the time. */
    fun progress(strength: Double, share: Double): Double {
        val x = share.coerceIn(0.0, 1.0)
        return when (this) {
            LINEAR -> x
            EASE_OUT -> (1 + strength) * x - strength * x * x
            EASE_IN -> (1 - strength) * x + strength * x * x
            EASE_IN_OUT -> if (x < 0.5) {
                EASE_IN.progress(strength, 2 * x) / 2
            } else {
                0.5 + EASE_OUT.progress(strength, 2 * x - 1) / 2
            }
        }
    }

    /** The curve behind the cover. It starts at the speed the other one ended with, so nothing jerks. */
    val afterCover: MotionCurve
        get() = when (this) {
            EASE_OUT -> EASE_IN
            EASE_IN -> EASE_OUT
            else -> this
        }

    /** The moment of the source shown at a moment of the clip. The cover, the length and the sound stay in place. */
    fun sourceTime(strength: Double, duration: Double, cover: Double, time: Double): Double {
        val stop = cover.coerceIn(0.0, duration)
        if (time < stop) return stop * progress(strength, time / stop)
        val rest = duration - stop
        if (rest <= 0.0) return duration
        return stop + rest * afterCover.progress(strength, (time - stop) / rest)
    }
}

enum class CollageLayout(val id: String) { ROWS("rows"), COLUMNS("columns") }

/** A rectangle in pixels, y counted downwards. */
data class PixelRect(val x: Double, val y: Double, val width: Double, val height: Double)

/** Zoom 1 fills the panel. The offset is a share of the panel size, positive is right and down. */
data class PanelFraming(
    val zoom: Double = 1.0,
    val offsetX: Double = 0.0,
    val offsetY: Double = 0.0,
    /** Optional resting/cover frame (seconds in this video) shown at the Live Photo's main frame. */
    val coverSec: Double? = null,
)

/**
 * Start offset in a looping collage video so that at [clipCover] seconds into the output clip,
 * this panel lands on [coverSec] while still playing continuously for the full clip.
 */
fun panelStartOffset(coverSec: Double, clipCover: Double, duration: Double): Double {
    val dur = max(0.05, duration)
    val target = coverSec.coerceIn(0.0, max(0.0, dur - 0.05))
    val clip = max(0.0, clipCover)
    val rem = (target - clip) % dur
    return if (rem < 0.0) rem + dur else rem
}

/** The part of the canvas for each collage video, from top to bottom or left to right. */
fun collagePanels(count: Int, layout: CollageLayout): List<PixelRect> {
    val columns = layout == CollageLayout.COLUMNS
    val length = if (columns) StudioCanvas.WIDTH else StudioCanvas.HEIGHT
    val gap = max(4, (length * (if (columns) 0.008 else 0.00625)).roundToInt() / 2 * 2)
    val usable = length - gap * (count - 1)
    val panel = usable / count / 2 * 2
    val last = (usable - panel * (count - 1)) / 2 * 2
    return (0 until count).map { index ->
        val start = (index * (panel + gap)).toDouble()
        val size = (if (index == count - 1) last else panel).toDouble()
        if (columns) {
            PixelRect(start, 0.0, size, StudioCanvas.HEIGHT.toDouble())
        } else {
            PixelRect(0.0, start, StudioCanvas.WIDTH.toDouble(), size)
        }
    }
}

/** Where the whole picture is drawn, measured from the panel corner. It can be larger than the panel. */
fun drawnRect(
    sourceWidth: Double,
    sourceHeight: Double,
    panelWidth: Double,
    panelHeight: Double,
    framing: PanelFraming,
    staysInside: Boolean,
): PixelRect {
    val scale = max(panelWidth / sourceWidth, panelHeight / sourceHeight) * framing.zoom
    val width = sourceWidth * scale
    val height = sourceHeight * scale
    var dx = framing.offsetX * panelWidth
    var dy = framing.offsetY * panelHeight
    if (staysInside) {
        val roomX = abs(width - panelWidth) / 2
        val roomY = abs(height - panelHeight) / 2
        dx = dx.coerceIn(-roomX, roomX)
        dy = dy.coerceIn(-roomY, roomY)
    }
    return PixelRect((panelWidth - width) / 2 + dx, (panelHeight - height) / 2 + dy, width, height)
}

/** Limits a change from a finger or a slider: the picture never leaves its frame. */
fun limitFraming(
    framing: PanelFraming,
    sourceWidth: Double,
    sourceHeight: Double,
    panelWidth: Double,
    panelHeight: Double,
    minZoom: Double,
): PanelFraming {
    val zoom = framing.zoom.coerceIn(minZoom, ClipEdit.MAX_ZOOM)
    val scale = max(panelWidth / sourceWidth, panelHeight / sourceHeight) * zoom
    val roomX = min(1.0, abs(sourceWidth * scale / panelWidth - 1) / 2)
    val roomY = min(1.0, abs(sourceHeight * scale / panelHeight - 1) / 2)
    val safeCover = framing.coverSec?.takeIf { it.isFinite() && it >= 0.0 }
    return PanelFraming(zoom, framing.offsetX.coerceIn(-roomX, roomX), framing.offsetY.coerceIn(-roomY, roomY), safeCover)
}

/** How a longer clip is condensed for the iPhone Lock Screen's short wake animation. */
enum class WakeFit(val id: String) {
    OFF("off"),
    CLIP("clip"),
    WAKE("wake"),
}

data class ClipEdit(
    /** Only the main video is turned, also in a collage. */
    val turn: Turn = Turn(),
    val framing: PanelFraming = PanelFraming(),
    val blurredBackground: Boolean = true,
    val curve: MotionCurve = MotionCurve.EASE_OUT,
    /** 0 is the original speed. */
    val strength: Double = 0.0,
    /** How longer clips are condensed for the iPhone Lock Screen (`off`, `clip` = target length, `wake` = yellow 14-frame window). */
    val wakeFit: WakeFit = WakeFit.OFF,
    /** Target output duration in seconds when [wakeFit] is active (1.5..3.0). */
    val wakeTargetSec: Double = WAKE_DEFAULT_TARGET_SEC,
    /** What was chosen. A collage does not use it, see [direction]. */
    val playback: Playback = Playback.FORWARD,
    val layout: CollageLayout = CollageLayout.ROWS,
    /** The added videos, shown after the main one. */
    val collageVideos: List<StudioVideoInfo> = emptyList(),
    /** One entry per panel, the main video first. */
    val panels: List<PanelFraming> = List(MAX_VIDEOS) { PanelFraming() },
) {
    /** A picture that fills the screen in its own place is not a change. */
    val framed: Boolean get() = framing != PanelFraming()
    val isCollage: Boolean get() = collageVideos.isNotEmpty()
    val changesSpeed: Boolean get() = curve != MotionCurve.LINEAR && strength > 0.001

    /** The direction that is really used: the videos of a collage always play forward. */
    val direction: Playback get() = if (isCollage) Playback.FORWARD else playback

    /** The picture is placed on the Lock Screen canvas. A curve or a turn alone keeps the shape of the video. */
    val usesCanvas: Boolean get() = framed || isCollage

    val isEdited: Boolean get() = !turn.isNone || framed || isCollage || changesSpeed || wakeFit != WakeFit.OFF || direction != Playback.FORWARD

    val clampedWakeTarget: Double get() = wakeTargetSec.coerceIn(WAKE_DURATION_SEC, WAKE_MAX_TARGET_SEC)

    fun outputDuration(sourceDuration: Double): Double = when (wakeFit) {
        WakeFit.OFF -> sourceDuration
        WakeFit.CLIP -> if (sourceDuration > clampedWakeTarget + 0.01) clampedWakeTarget else sourceDuration
        WakeFit.WAKE -> clampedWakeTarget
    }

    fun timeScale(sourceDuration: Double): Double = when (wakeFit) {
        WakeFit.OFF -> 1.0
        WakeFit.CLIP -> {
            val out = outputDuration(sourceDuration)
            if (out > 0.0) sourceDuration / out else 1.0
        }
        WakeFit.WAKE -> max(1.0, sourceDuration / WAKE_WINDOW_SEC)
    }

    fun outputCover(sourceDuration: Double, relCover: Double): Double = when (wakeFit) {
        WakeFit.OFF -> relCover.coerceIn(0.0, max(0.0, sourceDuration))
        WakeFit.CLIP -> {
            val out = outputDuration(sourceDuration)
            (relCover / timeScale(sourceDuration)).coerceIn(0.0, max(0.0, out))
        }
        WakeFit.WAKE -> {
            val totalFrames = max(36, (clampedWakeTarget * WAKE_FPS).roundToInt())
            val coverFrame = max(14, totalFrames - 2)
            coverFrame / WAKE_FPS
        }
    }

    fun panelRects(): List<PixelRect> = if (isCollage) {
        collagePanels(collageVideos.size + 1, layout)
    } else {
        listOf(PixelRect(0.0, 0.0, StudioCanvas.WIDTH.toDouble(), StudioCanvas.HEIGHT.toDouble()))
    }

    fun framingOf(panel: Int): PanelFraming = if (isCollage) panels[panel] else framing

    /** Where a video is drawn, measured from the corner of its own panel. */
    fun drawn(panel: Int, video: StudioVideoInfo): PixelRect {
        val rect = panelRects()[panel]
        val shown = if (panel == 0) turned(video) else video
        return drawnRect(
            shown.displayWidth.toDouble(),
            shown.displayHeight.toDouble(),
            rect.width,
            rect.height,
            framingOf(panel),
            staysInside = isCollage,
        )
    }

    fun sourceTime(duration: Double, cover: Double, time: Double): Double =
        if (changesSpeed) curve.sourceTime(strength, duration, cover, time) else time

    companion object {
        const val MAX_ZOOM = 3.0
        const val MAX_VIDEOS = 3
        const val MAX_STRENGTH = 0.8
        /** The strength a newly chosen curve starts with. */
        const val NEW_STRENGTH = 0.5
        /** Output length bounds when [wakeFit] condenses a longer clip for the iPhone Lock Screen wake window. */
        const val WAKE_DURATION_SEC = 1.5
        const val WAKE_DEFAULT_TARGET_SEC = 2.3
        const val WAKE_MAX_TARGET_SEC = 3.0
        const val WAKE_FPS = 24.0
        const val WAKE_WINDOW_SEC = 14.0 / 24.0
    }
}

/** The zoom that shows the whole video on the canvas. */
fun fitZoom(video: StudioVideoInfo): Double {
    val shape = video.displayWidth.toDouble() / video.displayHeight * StudioCanvas.HEIGHT / StudioCanvas.WIDTH
    return min(shape, 1 / shape)
}

/**
 * The times of the written frames, and which one is the cover. [sources] are the times at which the frames of the video
 * are shown, without the repeated ones, and [order] says which frame that is, counted without the repeated ones.
 */
class OutputFrames(
    val times: List<Double>,
    val coverIndex: Int,
    val blended: Boolean,
    val sources: List<Double>,
    val order: List<Int>,
) {
    val cover: Double get() = times[coverIndex]

    /** The place of the cover in [sources] and [order]. */
    val coverPlace: Int get() = sources.indexOf(cover)
}

/**
 * @param frames times of the source frames, from 0, in order
 * @param wantedCover the chosen moment; the frame on screen at that moment becomes the cover
 * @param knownFps the frame rate of the video, 0 when it is not known
 * @param meets the videos of a collage have different frame times once repeats are left out, so they meet at 60 fps
 * @param repeated times of the frames that only repeat the one before. They are left out, and the others are spaced evenly
 * @param direction comes after the repair and before the motion curve
 */
fun planOutputFrames(
    frames: List<Double>,
    duration: Double,
    wantedCover: Double,
    changesSpeed: Boolean,
    knownFps: Double = 0.0,
    repeated: List<Double> = emptyList(),
    meets: Boolean = false,
    direction: Playback = Playback.FORWARD,
    wakeFit: WakeFit = WakeFit.OFF,
    wakeTargetSec: Double = ClipEdit.WAKE_DEFAULT_TARGET_SEC,
): OutputFrames {
    val kept = frames.filter { frame -> repeated.none { abs(it - frame) < 0.001 } }
    val keptCover = kept.lastOrNull { it <= wantedCover + 0.001 } ?: kept.first()
    val isRepaired = kept.size < frames.size
    val repaired = if (isRepaired) evenlySpaced(kept, keptCover, duration) else frames
    val turned = direction.plan(repaired, duration).filter { direction == Playback.FORWARD || it.second < duration - 0.001 }
    val order = turned.map { it.first }
    val shown = turned.map { it.second }
    val cover = if (direction == Playback.FORWARD) {
        keptCover
    } else {
        shown.lastOrNull { it <= wantedCover + 0.001 } ?: shown.first()
    }
    val target = wakeTargetSec.coerceIn(ClipEdit.WAKE_DURATION_SEC, ClipEdit.WAKE_MAX_TARGET_SEC)
    if (wakeFit == WakeFit.WAKE) {
        val totalFrames = max(36, (target * ClipEdit.WAKE_FPS).roundToInt())
        val coverFrame = max(14, totalFrames - 2)
        val times = (0 until totalFrames).map { it / ClipEdit.WAKE_FPS }
        return OutputFrames(times, coverFrame, blended = true, sources = shown, order = order)
    }
    val outDuration = if (wakeFit == WakeFit.CLIP && duration > target + 0.01) target else duration
    val timeScale = if (outDuration > 0.0) duration / outDuration else 1.0
    val condensing = timeScale > 1.005
    val outCover = (cover / timeScale).coerceIn(0.0, max(0.0, outDuration))
    val sourceFps = kept.size / duration
    val rate = when {
        condensing -> ClipEdit.WAKE_FPS
        changesSpeed || meets -> LockScreen.MAX_FPS
        // A counted rate is not exact, so it gets some room.
        isRepaired || knownFps <= 0.0 -> when {
            sourceFps < LockScreen.MIN_FPS - 0.5 -> LockScreen.TARGET_FPS
            sourceFps > LockScreen.MAX_FPS + 0.9 -> LockScreen.MAX_FPS
            else -> null
        }
        else -> LockScreen.adjustedFps(knownFps)
    } ?: return OutputFrames(shown, shown.indexOf(cover), blended = false, sources = shown, order = order)

    val before = (outCover * rate).roundToInt()
    val after = max(1, floor((outDuration - outCover) * rate + 1e-6).toInt())
    val times = (0 until before).map { outCover * it / before } +
        (0 until after).map { outCover + (outDuration - outCover) * it / after }
    // Filling up a slow video by repeating frames would stutter, so frames in between are mixed.
    return OutputFrames(times, before, blended = condensing || changesSpeed || meets || rate > sourceFps + 0.5, sources = shown, order = order)
}

/**
 * Turns a place in the upright picture (from the top left, 0 to 1) into the place in the stored one,
 * counted from the bottom left as a camera texture expects. The upright picture is the one after the user's [turn].
 * Column-major, for a shader.
 */
fun uprightMatrix(rotationDegrees: Int, turn: Turn = Turn()): FloatArray {
    // Each row: how x and y are made from the upright u, v and 1.
    val (storedX, storedY) = when (rotationDegrees) {
        90 -> floatArrayOf(0f, 1f, 0f) to floatArrayOf(1f, 0f, 0f)
        180 -> floatArrayOf(-1f, 0f, 1f) to floatArrayOf(0f, 1f, 0f)
        270 -> floatArrayOf(0f, -1f, 1f) to floatArrayOf(-1f, 0f, 1f)
        else -> floatArrayOf(1f, 0f, 0f) to floatArrayOf(0f, -1f, 1f)
    }
    val x = turn.undoneIn(storedX)
    val y = turn.undoneIn(storedY)
    return floatArrayOf(x[0], y[0], 0f, 0f, x[1], y[1], 0f, 0f, 0f, 0f, 1f, 0f, x[2], y[2], 0f, 1f)
}

/** Whether a video file ends before its last box does, as after an interrupted copy. [read] returns bytes at a place. */
fun isCutOff(length: Long, read: (Long, Int) -> ByteArray?): Boolean {
    var at = 0L
    while (at < length) {
        val head = read(at, 16) ?: return false
        if (head.size < 8) return true
        fun number(from: Int, count: Int) = (from until from + count).fold(0L) { all, i -> all shl 8 or (head[i].toLong() and 0xff) }
        val size = when (val short = number(0, 4)) {
            0L -> return false // reaches to the end of the file
            1L -> if (head.size < 16) return true else number(8, 8)
            else -> short
        }
        if (size < 8) return false // not this kind of file
        at += size
    }
    return at > length
}

/** The video that ends up in the photo. [keepOriginal] copies it as it is. */
fun writtenVideo(video: StudioVideoInfo, edit: ClipEdit, keepOriginal: Boolean): StudioVideoInfo {
    if (keepOriginal) return video
    val (width, height) = edit.turned(video).let { it.displayWidth to it.displayHeight }
    val size = when {
        edit.usesCanvas -> PixelSize(StudioCanvas.WIDTH, StudioCanvas.HEIGHT)
        else -> LockScreen.smallerSize(width, height)
            ?: (if (edit.changesSpeed) LockScreen.enlargedSize(width, height) else null)
            ?: PixelSize(width, height)
    }
    return video.copy(
        width = size.width,
        height = size.height,
        rotationDegrees = 0,
        fileSizeBytes = 0L, // the encoder sets the data rate, and a video that is too heavy is never copied
        turn = Turn(),
        fps = when {
            video.fps <= 0.0 -> 0.0
            edit.wakeFit != WakeFit.OFF -> ClipEdit.WAKE_FPS
            edit.changesSpeed -> LockScreen.MAX_FPS
            else -> LockScreen.adjustedFps(video.fps) ?: video.fps
        },
    )
}

/** A clip that starts later is encoded: a copy begins at the key frame before it, which can be seconds earlier. */
private const val LATEST_COPIED_START_MS = 50L

/** Whether a clip has to be encoded. Any other clip is copied as it is. */
fun needsEncoding(video: StudioVideoInfo, edit: ClipEdit, keepOriginal: Boolean, hasRepeats: Boolean, startMs: Long): Boolean =
    !keepOriginal && (
        startMs > LATEST_COPIED_START_MS || edit.isEdited || hasRepeats || LockScreen.adjustedFps(video.fps) != null ||
            LockScreen.smallerSize(video.displayWidth, video.displayHeight) != null || LockScreen.isTooHeavy(video)
        )

/** The adjustments a newly opened video starts with. A small one moves on the Lock Screen only when it is slowed. */
fun startingEdit(video: StudioVideoInfo): ClipEdit =
    ClipEdit(strength = if (isSmallVideo(video, ClipEdit())) LockScreen.SMALL_VIDEO_STRENGTH else 0.0)

/** Too small for the Lock Screen unless the motion is smoothed. */
fun isSmallVideo(video: StudioVideoInfo, edit: ClipEdit): Boolean =
    !edit.usesCanvas && edit.turned(video).let { LockScreen.enlargedSize(it.displayWidth, it.displayHeight) } != null
