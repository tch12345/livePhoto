package com.livephotostudio.bridge.domain

import com.livephotostudio.core.ScannedFrame
import com.livephotostudio.core.bestMoment
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.roundToInt

/** Compares the search for a good moment with `spec/best-moment.json`, which all apps share. */
class BestMomentTest {
    private val spec = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "spec/best-moment.json") }
        .first { it.isFile }
        .readText()

    /** null when the value is missing or `null`. */
    private fun number(part: String, key: String) = Regex("\"$key\":\\s*([0-9.]+)").find(part)?.groupValues?.get(1)?.toDouble()

    @Test
    fun findsTheMomentsOfTheSharedExamples() {
        val fps = number(spec, "fps")!!
        val cases = spec.substringAfter("\"cases\"").split("\"name\":").drop(1)
        assertEquals(5, cases.size)
        for (case in cases) {
            val frames = ArrayList<ScannedFrame>()
            for (part in Regex("\\{[^{}]*}").findAll(case.substringAfter("\"parts\"").substringBefore("]")).map { it.value }) {
                for (index in 0 until (number(part, "seconds")!! * fps).roundToInt()) {
                    val cut = number(part, "cut").takeIf { index == 0 }
                    frames += ScannedFrame(
                        frames.size / fps, cut ?: number(part, "mean")!!, cut ?: number(part, "peak")!!, number(part, "sharp")!!,
                    )
                }
            }
            val end = case.substringAfter("]")
            number(end, "crisp")?.let { crisp ->
                val at = (crisp * fps).roundToInt()
                frames[at] = frames[at].copy(sharp = frames[at].sharp * 2)
            }
            val found = bestMoment(frames, frames.size / fps)
            val start = number(end, "start")
            if (start == null) {
                assertNull(case, found)
            } else {
                assertNotNull(case, found)
                assertEquals(case, start, found!!.startSec, 0.001)
                assertEquals(case, number(end, "keyframe")!!, found.keyframeSec, 0.001)
                assertEquals(2.5, found.durationSec, 0.0)
            }
        }
        assertNull(bestMoment(emptyList(), 10.0))
    }

    @Test
    fun measuresMovementAndDetail() {
        val scan = FrameScan()
        val grey = FloatArray(FrameScan.COLUMNS * FrameScan.ROWS) { 100.4f }
        scan.add(0.0, grey)
        assertEquals(ScannedFrame(0.0, 0.0, 0.0, 0.0), scan.frames[0])
        // One brighter pixel: 4 times its own difference, and once for each of its 4 neighbours.
        scan.add(0.1, grey.copyOf().also { it[60 * FrameScan.COLUMNS + 100] += 90f })
        val moved = scan.frames[1]
        assertEquals(10.0, moved.peak, 0.001)
        assertEquals(10.0 / (80 * 45), moved.mean, 0.0001)
        assertEquals(8 * 90.0 / (238 * 133), moved.sharp, 0.0001)
    }

    @Test
    fun looksAtThirtyPicturesASecondAtMost() {
        for ((fps, wanted) in listOf(24 to 24, 30 to 30, 60 to 30, 120 to 30)) {
            val scan = FrameScan()
            val black = FloatArray(FrameScan.COLUMNS * FrameScan.ROWS)
            for (index in 0 until fps) if (scan.wants(index / fps.toDouble())) scan.add(index / fps.toDouble(), black)
            assertEquals("$fps", wanted, scan.frames.size)
        }
        assertTrue(FrameScan().wants(0.0))
    }

    @Test
    fun smallPicturesFillTheGridToo() {
        val grid = BrightnessGrid.shrunk(120, 200, 240, 135) { _, line -> line.fill(50) }
        assertEquals(240 * 135, grid.size)
        assertFalse(grid.any { it != 50f })
    }
}
