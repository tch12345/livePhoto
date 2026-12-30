package com.livephotostudio.bridge.domain

import com.livephotostudio.core.FrameChange
import com.livephotostudio.core.ScannedFrame
import kotlin.math.abs
import kotlin.math.roundToInt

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
