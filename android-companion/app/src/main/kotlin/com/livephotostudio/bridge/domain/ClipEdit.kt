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
)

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
    return PanelFraming(zoom, framing.offsetX.coerceIn(-roomX, roomX), framing.offsetY.coerceIn(-roomY, roomY))
}

data class ClipEdit(
    /** false keeps the shape of the video. */
    val framed: Boolean = false,
    val framing: PanelFraming = PanelFraming(),
    val blurredBackground: Boolean = true,
    val curve: MotionCurve = MotionCurve.LINEAR,
    val strength: Double = DEFAULT_STRENGTH,
    val layout: CollageLayout = CollageLayout.ROWS,
    /** The added videos, shown after the main one. */
    val collageVideos: List<StudioVideoInfo> = emptyList(),
    /** One entry per panel, the main video first. */
    val panels: List<PanelFraming> = List(MAX_VIDEOS) { PanelFraming() },
) {
    val isCollage: Boolean get() = collageVideos.isNotEmpty()
    val changesSpeed: Boolean get() = curve != MotionCurve.LINEAR && strength > 0.001

    /** An edited clip is written once in the shape of the Lock Screen. Any other clip is copied as it is. */
    val isEdited: Boolean get() = framed || isCollage || changesSpeed

    fun panelRects(): List<PixelRect> = if (isCollage) {
        collagePanels(collageVideos.size + 1, layout)
    } else {
        listOf(PixelRect(0.0, 0.0, StudioCanvas.WIDTH.toDouble(), StudioCanvas.HEIGHT.toDouble()))
    }

    fun framingOf(panel: Int): PanelFraming = if (isCollage) panels[panel] else framing

    /** Where a video is drawn, measured from the corner of its own panel. */
    fun drawn(panel: Int, video: StudioVideoInfo): PixelRect {
        val rect = panelRects()[panel]
        return drawnRect(
            video.displayWidth.toDouble(),
            video.displayHeight.toDouble(),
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
        const val MIN_STRENGTH = 0.05
        const val MAX_STRENGTH = 0.8
        const val DEFAULT_STRENGTH = 0.5
    }
}

/** The zoom that shows the whole video on the canvas. */
fun fitZoom(video: StudioVideoInfo): Double {
    val shape = video.displayWidth.toDouble() / video.displayHeight * StudioCanvas.HEIGHT / StudioCanvas.WIDTH
    return min(shape, 1 / shape)
}

/** The times of the written frames, and which one is the cover. */
class OutputFrames(val times: List<Double>, val coverIndex: Int, val blended: Boolean) {
    val cover: Double get() = times[coverIndex]
}

/**
 * @param frames times of the source frames, from 0, in order
 * @param wantedCover the chosen moment; the frame on screen at that moment becomes the cover
 */
fun planOutputFrames(frames: List<Double>, duration: Double, wantedCover: Double, changesSpeed: Boolean): OutputFrames {
    val cover = frames.lastOrNull { it <= wantedCover + 0.001 } ?: frames.first()
    val sourceFps = frames.size / duration
    // The Lock Screen needs 24 to 60 fps.
    val rate = when {
        changesSpeed -> 60.0
        sourceFps < 23.5 -> 30.0
        sourceFps > 60.9 -> 60.0
        else -> null
    } ?: return OutputFrames(frames, frames.indexOf(cover), blended = false)

    val before = (cover * rate).roundToInt()
    val after = max(1, floor((duration - cover) * rate + 1e-6).toInt())
    val times = (0 until before).map { cover * it / before } +
        (0 until after).map { cover + (duration - cover) * it / after }
    return OutputFrames(times, before, blended = changesSpeed || rate > sourceFps + 0.5)
}

/**
 * Turns a place in the upright picture (from the top left, 0 to 1) into the place in the stored one,
 * counted from the bottom left as a camera texture expects. Column-major, for a shader.
 */
fun uprightMatrix(rotationDegrees: Int): FloatArray {
    // Each row: how x and y are made from the upright u, v and 1.
    val (x, y) = when (rotationDegrees) {
        90 -> floatArrayOf(0f, 1f, 0f) to floatArrayOf(1f, 0f, 0f)
        180 -> floatArrayOf(-1f, 0f, 1f) to floatArrayOf(0f, 1f, 0f)
        270 -> floatArrayOf(0f, -1f, 1f) to floatArrayOf(-1f, 0f, 1f)
        else -> floatArrayOf(1f, 0f, 0f) to floatArrayOf(0f, -1f, 1f)
    }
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

/** The video that ends up in the photo: as it is, or in the shape of the Lock Screen after a change. */
fun writtenVideo(video: StudioVideoInfo, edit: ClipEdit): StudioVideoInfo =
    if (edit.isEdited) video.copy(width = StudioCanvas.WIDTH, height = StudioCanvas.HEIGHT, rotationDegrees = 0) else video
