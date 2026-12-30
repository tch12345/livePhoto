package com.livephotostudio.bridge.domain

import com.livephotostudio.core.FrameChange
import kotlin.math.abs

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

/** The times of the frames that are left, spaced evenly on both sides of the cover, which stays in place. */
fun evenlySpaced(kept: List<Double>, cover: Double, length: Double): List<Double> {
    val before = kept.indexOf(cover)
    val after = kept.size - before
    val first = kept.first()
    return kept.indices.map { index ->
        if (index < before) first + (cover - first) * index / before else cover + (length - cover) * (index - before) / after
    }
}
