package com.livephotostudio.bridge.domain

import kotlin.math.abs

/** How much one frame differs from the one before it, in brightness steps of 0-255. */
data class FrameChange(val mean: Double, val peak: Double)

/** The brightness of a frame averaged into 80x45 blocks, the grid every app compares. */
object BrightnessGrid {
    const val COLUMNS = 80
    const val ROWS = 45

    /**
     * Every pixel counts: with fewer samples, compression noise hides some of the repeated frames.
     * [readRow] fills an array with the brightness of one row. Returns null for a picture smaller than the grid.
     */
    fun of(width: Int, height: Int, readRow: (Int, ByteArray) -> Unit): FloatArray? =
        if (width < COLUMNS || height < ROWS) null else shrunk(width, height, COLUMNS, ROWS, readRow)

    /** The average brightness in [columns] by [rows] blocks. A smaller picture repeats some of its pixels. */
    fun shrunk(width: Int, height: Int, columns: Int, rows: Int, readRow: (Int, ByteArray) -> Unit): FloatArray {
        val line = ByteArray(width)
        val lefts = IntArray(columns) { it * width / columns }
        val rights = IntArray(columns) { maxOf(lefts[it] + 1, (it + 1) * width / columns) }
        val sums = LongArray(columns)
        val grid = FloatArray(columns * rows)
        for (row in 0 until rows) {
            val top = row * height / rows
            val bottom = maxOf(top + 1, (row + 1) * height / rows)
            sums.fill(0)
            for (y in top until bottom) {
                readRow(y, line)
                for (column in 0 until columns) {
                    var sum = 0
                    for (x in lefts[column] until rights[column]) sum += line[x].toInt() and 0xff
                    sums[column] += sum.toLong()
                }
            }
            for (column in 0 until columns) {
                grid[row * columns + column] = sums[column].toFloat() / ((bottom - top) * (rights[column] - lefts[column]))
            }
        }
        return grid
    }

    fun change(before: FloatArray, after: FloatArray): FrameChange {
        var sum = 0f
        var peak = 0f
        for (index in after.indices) {
            val moved = abs(after[index] - before[index])
            sum += moved
            if (moved > peak) peak = moved
        }
        return FrameChange((sum / after.size).toDouble(), peak.toDouble())
    }
}

/**
 * How evenly a clip moves. The same rules as `analyze_motion` in crates/livephoto-core and `FrameMotion.swift`,
 * tested with `spec/clip-repair.json`.
 */
class FrameMotion(changes: List<FrameChange>, fps: Double) {
    /** What is left after the repeated frames are taken out. */
    data class Smoothed(val status: StudioCheckStatus, val fps: Double)

    private class Verdict(val status: StudioCheckStatus, val frozen: Int, val jumps: Int)

    /** Numbers of the frames that only repeat the one before. */
    val repeated: List<Int> = repeatedFrames(changes)
    val totalFrames: Int = changes.size + 1
    val status: StudioCheckStatus
    val frozenFrames: Int
    val jumps: Int
    val smoothed: Smoothed?

    init {
        val asIs = classify(changes)
        jumps = asIs.jumps
        if (repeated.isEmpty()) {
            status = asIs.status
            frozenFrames = asIs.frozen
            smoothed = null
        } else {
            frozenFrames = maxOf(asIs.frozen, repeated.size)
            // A picture held twice this often is visible as a regular stutter.
            val stutters = repeated.size > changes.size * 0.05
            status = if (asIs.status == StudioCheckStatus.PASS && stutters) StudioCheckStatus.WARN else asIs.status
            val copies = repeated.toSet()
            val real = changes.filterIndexed { index, _ -> index + 1 !in copies }
            val rate = fps * (real.size + 1) / totalFrames
            smoothed = Smoothed(
                classify(real).status,
                if (rate < LockScreen.MIN_FPS - 0.5) LockScreen.TARGET_FPS else minOf(rate, LockScreen.MAX_FPS),
            )
        }
    }

    companion object {
        /** What uneven motion takes off the readiness score, so that a warning never stands beside 100 points. */
        fun penalty(status: StudioCheckStatus): Int = when (status) {
            StudioCheckStatus.PASS -> 0
            StudioCheckStatus.WARN -> 15
            StudioCheckStatus.FAIL -> 40
        }

        /** Long freezes and hard cuts are what Lock Screen motion handles badly. */
        private fun classify(changes: List<FrameChange>): Verdict {
            if (changes.isEmpty()) return Verdict(StudioCheckStatus.FAIL, 0, 0)
            var frozen = 0
            var run = 0
            var longestRun = 0
            for (change in changes) {
                // Below a peak of 1.5 no part of the picture moved: what is left is compression noise.
                run = if (change.mean < 0.15 && change.peak < 1.5) run + 1 else 0
                if (run > 0) frozen += 1
                longestRun = maxOf(longestRun, run)
            }
            val cut = maxOf(changes.map { it.mean }.sorted()[changes.size / 2] * 4.5, 8.0)
            val jumps = changes.count { it.mean > cut }
            val share = frozen.toDouble() / changes.size
            val status = when {
                share > 0.35 || jumps >= 2 || longestRun >= 12 -> StudioCheckStatus.FAIL
                share > 0.12 || jumps >= 1 || longestRun >= 6 -> StudioCheckStatus.WARN
                else -> StudioCheckStatus.PASS
            }
            return Verdict(status, frozen, jumps)
        }

        private const val NEIGHBOURS = 8
        private const val LONGEST_RUN = 5
        private const val FEWEST = 3

        /**
         * Frames that only repeat the one before, as when 24 or 54 pictures a second are stored as 60. Each is far more
         * alike than its neighbours are. A longer still moment belongs to the video and is kept.
         */
        private fun repeatedFrames(changes: List<FrameChange>): List<Int> {
            fun usual(values: List<Double>) = values.sorted()[values.size * 85 / 100]
            val window = 2 * NEIGHBOURS + 1
            val alike = changes.mapIndexed { index, change ->
                // The same number of neighbours at the ends of the clip as in the middle.
                val from = minOf(maxOf(0, index - NEIGHBOURS), maxOf(0, changes.size - window))
                val near = changes.subList(from, minOf(from + window, changes.size))
                change.peak < 2.5 && change.mean < usual(near.map { it.mean }) * 0.45 &&
                    change.peak < usual(near.map { it.peak }) * 0.35
            }
            val found = ArrayList<Int>()
            var index = 0
            while (index < alike.size) {
                var run = 0
                while (index + run < alike.size && alike[index + run]) run += 1
                // changes[i] compares frame i + 1 with frame i.
                if (run <= LONGEST_RUN) found += index + 1..index + run
                index += run + 1
            }
            val total = changes.size + 1
            val copies = found.toSet()
            val kept = (0 until total).filter { it !in copies }
            // Even spacing may move a picture by 4% of the clip at most.
            val shift = kept.withIndex().maxOf { (place, frame) -> abs(place.toDouble() / kept.size - frame.toDouble() / total) }
            return if (found.size < FEWEST || shift > 0.04) emptyList() else found
        }
    }
}

/** The times of the frames that are left, spaced evenly on both sides of the cover, which stays in place. */
fun evenlySpaced(kept: List<Double>, cover: Double, length: Double): List<Double> {
    val before = kept.indexOf(cover)
    val after = kept.size - before
    val first = kept.first()
    return kept.indices.map { index ->
        if (index < before) first + (cover - first) * index / before else cover + (length - cover) * (index - before) / after
    }
}
