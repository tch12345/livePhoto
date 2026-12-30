package com.livephotostudio.bridge.domain

import com.livephotostudio.core.ClipFacts
import com.livephotostudio.core.ClipTiming
import com.livephotostudio.core.CollageLayout
import com.livephotostudio.core.EditLimits
import com.livephotostudio.core.ExportChoices
import com.livephotostudio.core.MotionCurve
import com.livephotostudio.core.PanelFraming
import com.livephotostudio.core.PixelRect
import com.livephotostudio.core.Playback
import com.livephotostudio.core.VideoAdaptation
import com.livephotostudio.core.WakeFit
import com.livephotostudio.core.editLimits
import com.livephotostudio.core.enlargedSize
import com.livephotostudio.core.evaluateClip
import com.livephotostudio.core.neededAdaptation
import com.livephotostudio.core.placePanels
import com.livephotostudio.core.placePicture
import com.livephotostudio.core.playbackPlan
import com.livephotostudio.core.sourceMoments
import com.livephotostudio.core.timedClip
import com.livephotostudio.core.wholePictureZoom
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/** The phone-shaped picture of a framed video or a collage. */
object StudioCanvas {
    val WIDTH = ClipEdit.LIMITS.canvasWidth
    val HEIGHT = ClipEdit.LIMITS.canvasHeight
}

/** The moment of the video shown at one moment of the clip. Many at once are quicker with [sourceMoments]. */
fun ClipTiming.sourceMoment(time: Double): Double = sourceMoments(this, listOf(time)).first()

/** What the user changed. The Rust core does the maths, the same as in every other app. */
data class ClipEdit(
    /** Of the main video. Each added one has its own in [panels], see [turnOf]. */
    val turn: Turn = Turn(),
    val framing: PanelFraming = PanelFraming(),
    val blurredBackground: Boolean = true,
    /** Used when [strength] is above 0. */
    val curve: MotionCurve = MotionCurve.EASE_OUT,
    /** 0 is the original speed. */
    val strength: Double = 0.0,
    /** How longer clips are condensed for the iPhone Lock Screen (`off`, `clip` = target length, `wake` = yellow 14-frame window). */
    val wakeFit: WakeFit = WakeFit.OFF,
    /** Target output duration in seconds when [wakeFit] is active (1.5..3.0). */
    val wakeTargetSec: Double = DEFAULT_WAKE_TARGET_SEC,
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
    val changesSpeed: Boolean get() = strength > 0.001

    /** The direction that is really used: the videos of a collage always play forward. */
    val direction: Playback get() = if (isCollage) Playback.FORWARD else playback

    /** The picture is placed on the Lock Screen canvas. A curve or a turn alone keeps the shape of the video. */
    val usesCanvas: Boolean get() = framed || isCollage

    val isEdited: Boolean get() = !turn.isNone || framed || isCollage || changesSpeed || wakeFit != WakeFit.OFF || direction != Playback.FORWARD

    /** The longest clip that can be chosen. A condensed one may be longer. */
    val longestClipMs: Long
        get() = if (wakeFit == WakeFit.OFF) StudioTrimDefaults.MAX_CLIP_MS else (LIMITS.wakeMaxSourceSec * 1000).roundToLong()

    /** How a clip of this length with its main frame at [cover] runs. The core counts the rest, see [timedClip]. */
    fun timing(duration: Double, cover: Double) = ClipTiming(duration, cover, curve, strength, wakeFit, wakeTargetSec)

    /** Only the motion curve, for the preview and its drawing, which show the clip before it is condensed. */
    fun curveTiming(duration: Double, cover: Double) = timing(duration, cover).copy(wakeFit = WakeFit.OFF)

    fun choices(keepOriginal: Boolean) = ExportChoices(
        keepOriginal = keepOriginal, edited = isEdited, framed = usesCanvas, changesSpeed = changesSpeed,
        wakeFit = wakeFit, wakeTargetSec = wakeTargetSec, forAndroid = true,
    )

    fun panelRects(): List<PixelRect> = placePanels(if (isCollage) collageVideos.size + 1 else 1, layout)

    fun framingOf(panel: Int): PanelFraming = if (isCollage) panels[panel] else framing

    /** Where a video is drawn, measured from the corner of its own panel. */
    fun drawn(panel: Int, video: StudioVideoInfo): PixelRect {
        val rect = panelRects()[panel]
        val shown = turned(video, panel)
        return placePicture(
            shown.displayWidth.toDouble(),
            shown.displayHeight.toDouble(),
            rect.width,
            rect.height,
            framingOf(panel),
            staysInside = isCollage,
        )
    }

    companion object {
        val LIMITS: EditLimits = editLimits()
        const val MAX_VIDEOS = 3
        /** The strength a newly chosen curve starts with. */
        const val NEW_STRENGTH = 0.5
        const val DEFAULT_WAKE_TARGET_SEC = 2.3
    }
}

/** The zoom that shows the whole video on the canvas. */
fun fitZoom(video: StudioVideoInfo): Double = wholePictureZoom(
    video.displayWidth.toDouble(), video.displayHeight.toDouble(), StudioCanvas.WIDTH.toDouble(), StudioCanvas.HEIGHT.toDouble(),
)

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
    wakeTargetSec: Double = ClipEdit.DEFAULT_WAKE_TARGET_SEC,
): OutputFrames {
    val kept = frames.filter { frame -> repeated.none { abs(it - frame) < 0.001 } }
    val keptCover = kept.lastOrNull { it <= wantedCover + 0.001 } ?: kept.first()
    val isRepaired = kept.size < frames.size
    val repaired = if (isRepaired) evenlySpaced(kept, keptCover, duration) else frames
    val turned = playbackPlan(direction, repaired, duration).filter { direction == Playback.FORWARD || it.time < duration - 0.001 }
    val order = turned.map { it.index }
    val shown = turned.map { it.time }
    val cover = if (direction == Playback.FORWARD) {
        keptCover
    } else {
        shown.lastOrNull { it <= wantedCover + 0.001 } ?: shown.first()
    }
    val clip = timedClip(ClipTiming(duration, cover, MotionCurve.EASE_OUT, 0.0, wakeFit, wakeTargetSec))
    val wakeFps = ClipEdit.LIMITS.wakeFps
    if (wakeFit == WakeFit.WAKE) {
        val times = (0 until (clip.duration * wakeFps).roundToInt()).map { it / wakeFps }
        return OutputFrames(times, (clip.cover * wakeFps).roundToInt(), blended = true, sources = shown, order = order)
    }
    val (outDuration, outCover) = clip.duration to clip.cover
    val sourceFps = kept.size / duration
    val rate = when {
        clip.condenses -> wakeFps
        changesSpeed || meets -> LockScreen.LIMITS.maxFps
        // A counted rate is not exact, so it gets some room.
        isRepaired || knownFps <= 0.0 -> LockScreen.adjustedFps(if (sourceFps < 30) sourceFps + 0.5 else sourceFps - 0.4)
        else -> LockScreen.adjustedFps(knownFps)
    } ?: return OutputFrames(shown, shown.indexOf(cover), blended = false, sources = shown, order = order)

    val before = (outCover * rate).roundToInt()
    val after = max(1, floor((outDuration - outCover) * rate + 1e-6).toInt())
    val times = (0 until before).map { outCover * it / before } +
        (0 until after).map { outCover + (outDuration - outCover) * it / after }
    // Filling up a slow video by repeating frames would stutter, so frames in between are mixed.
    return OutputFrames(times, before, blended = clip.condenses || changesSpeed || meets || rate > sourceFps + 0.5, sources = shown, order = order)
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

/** What the rules of the core need. The size is the one that is shown, after every turn. */
fun StudioVideoInfo.facts() = ClipFacts(displayWidth, displayHeight, fps, durationMs / 1000.0, fileSizeBytes, isPassthroughCompatible = true)

/** What an encoded copy needs, so that the Lock Screen moves it. A file that does not say its frame rate is not changed because of it. */
fun StudioVideoInfo.adaptation(): VideoAdaptation = neededAdaptation(facts()).let { if (fps > 0) it else it.copy(fps = null) }

/** The video that ends up in the photo, for a clip of [clipMs]. [keepOriginal] copies it as it is. */
fun writtenVideo(video: StudioVideoInfo, clipMs: Long, edit: ClipEdit, keepOriginal: Boolean): StudioVideoInfo {
    if (keepOriginal) return video
    val length = clipMs / 1000.0
    val written = evaluateClip(edit.turned(video).facts(), 0.0, length, length / 2, edit.choices(keepOriginal = false), null)
    val setsRate = edit.changesSpeed || timedClip(edit.timing(length, 0.0)).condenses
    return video.copy(
        width = written.outputSize.width,
        height = written.outputSize.height,
        rotationDegrees = 0,
        fileSizeBytes = 0L, // the encoder sets the data rate, and a video that is too heavy is never copied
        turn = Turn(),
        // It stays unknown when the file does not say it and nothing changes it.
        fps = if (video.fps > 0.0 || setsRate) written.outputFps else 0.0,
    )
}

/** A clip that starts later is encoded: a copy begins at the key frame before it, which can be seconds earlier. */
private const val LATEST_COPIED_START_MS = 50L

/** Whether a clip has to be encoded. Any other clip is copied as it is. */
fun needsEncoding(video: StudioVideoInfo, edit: ClipEdit, keepOriginal: Boolean, hasRepeats: Boolean, startMs: Long): Boolean =
    !keepOriginal && (
        startMs > LATEST_COPIED_START_MS || edit.isEdited || hasRepeats ||
            video.adaptation().let { it.size != null || it.fps != null || it.lighter }
        )

/** The adjustments a newly opened video starts with. A small one moves on the Lock Screen only when it is slowed. */
fun startingEdit(video: StudioVideoInfo): ClipEdit =
    ClipEdit(strength = if (isSmallVideo(video, ClipEdit())) ClipEdit.LIMITS.smoothStrength else 0.0)

/** Too small for the Lock Screen unless the motion is smoothed. */
fun isSmallVideo(video: StudioVideoInfo, edit: ClipEdit): Boolean =
    !edit.usesCanvas && edit.turned(video).let { enlargedSize(it.displayWidth, it.displayHeight) } != null
