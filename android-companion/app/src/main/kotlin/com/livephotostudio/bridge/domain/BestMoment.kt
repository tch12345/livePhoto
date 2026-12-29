package com.livephotostudio.bridge.domain

import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** One frame of a scan: how much it differs from the one before it, and how much fine detail it shows. */
data class ScannedFrame(val time: Double, val mean: Double, val peak: Double, val sharp: Double)

data class BestMoment(val startSec: Double, val durationSec: Double, val keyframeSec: Double)

/** Turns small gray pictures into [frames], the same measures as `scanned_frames` in crates/windows-bridge. */
class FrameScan {
    val frames = ArrayList<ScannedFrame>()
    private var previous: FloatArray? = null

    /** More than [FPS] pictures a second are not looked at. */
    fun wants(time: Double): Boolean = frames.isEmpty() || time - frames.last().time >= 0.9 / FPS

    /** [gray] holds [COLUMNS] times [ROWS] values of 0-255. */
    fun add(time: Double, gray: FloatArray) {
        val pixels = IntArray(gray.size) { gray[it].roundToInt() }
        var detail = 0L
        for (y in 1 until ROWS - 1) {
            for (at in y * COLUMNS + 1 until (y + 1) * COLUMNS - 1) {
                detail += abs(4 * pixels[at] - pixels[at - 1] - pixels[at + 1] - pixels[at - COLUMNS] - pixels[at + COLUMNS])
            }
        }
        // Movement is compared in blocks of 3 by 3.
        val blocks = FloatArray(COLUMNS / 3 * (ROWS / 3))
        for (y in 0 until ROWS) for (x in 0 until COLUMNS) blocks[y / 3 * (COLUMNS / 3) + x / 3] += pixels[y * COLUMNS + x] / 9f
        val change = previous?.let { BrightnessGrid.change(it, blocks) } ?: FrameChange(0.0, 0.0)
        previous = blocks
        frames += ScannedFrame(time, change.mean, change.peak, detail.toDouble() / ((COLUMNS - 2) * (ROWS - 2)))
    }

    companion object {
        /** The longest part of a video that is looked at, so that a tap never takes minutes. */
        const val SECONDS = 60.0
        const val FPS = 30.0
        const val COLUMNS = 240
        const val ROWS = 135
    }
}

private const val CLIP = 2.5
private const val STEP = 0.25
/** Where the cover may lie in the clip. iOS plays the frames before it. */
private const val COVER_FROM = 0.6
private const val COVER_TO = 0.85
/** Average change of brightness (0-255) of movement that is easy to see and still calm. */
private const val LIVELY = 1.5
private const val RESTLESS = 6.0

/**
 * A good moment in a long video: no hard cut, even and visible motion, and a sharp cover. The same rule as `highlight.rs`
 * in crates/livephoto-core, tested with `spec/best-moment.json`. null when the video is too short to choose from.
 */
fun bestMoment(frames: List<ScannedFrame>, videoSec: Double): BestMoment? {
    val last = min(videoSec, (frames.lastOrNull() ?: return null).time) - CLIP
    if (last < STEP) return null
    val sharpest = max(Double.MIN_VALUE, frames.maxOf { it.sharp })
    var best: BestMoment? = null
    var bestScore = 0.0
    for (step in 0..floor(last / STEP).toInt()) {
        val start = step * STEP
        fun within(from: Double, to: Double) = frames.filter { it.time >= start + from && it.time <= start + to }
        // The first frame is compared with one outside of the clip, which does not matter here.
        val changes = within(0.0, CLIP).drop(1).map { FrameChange(it.mean, it.peak) }
        val cover = within(CLIP * COVER_FROM, CLIP * COVER_TO).maxByOrNull { it.sharp } ?: continue
        if (changes.isEmpty()) continue
        val motion = FrameMotion(changes, FrameScan.FPS)
        val moved = changes.sumOf { it.mean } / changes.size
        val visible = min(moved / LIVELY, 1.0) - ((moved - RESTLESS) / RESTLESS).coerceIn(0.0, 1.0)
        val score = -FrameMotion.penalty(motion.status) - (if (motion.jumps > 0) 60.0 else 0.0) +
            20.0 * visible + 15.0 * cover.sharp / sharpest
        // The earlier moment wins when two are nearly the same.
        if (best == null || score > bestScore + 0.5) {
            best = BestMoment(start, CLIP, cover.time)
            bestScore = score
        }
    }
    return best
}
