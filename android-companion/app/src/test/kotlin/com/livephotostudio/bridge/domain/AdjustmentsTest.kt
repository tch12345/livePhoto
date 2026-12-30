package com.livephotostudio.bridge.domain

import com.livephotostudio.core.ClipTiming
import com.livephotostudio.core.CollageLayout
import com.livephotostudio.core.MotionCurve
import com.livephotostudio.core.PanelFraming
import com.livephotostudio.core.WakeFit
import com.livephotostudio.core.limitedFraming
import com.livephotostudio.core.placePanels
import com.livephotostudio.core.placePicture
import com.livephotostudio.core.timedClip
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Compares the framing, collage and motion maths with `spec/adjustments.json`, which all apps share. */
class AdjustmentsTest {

    private val spec = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "spec/adjustments.json") }
        .first { it.isFile }
        .readText()
        .replace(Regex("\\s+"), "")

    /** The objects of a list that has no lists of objects inside. */
    private fun cases(name: String): List<String> =
        Regex("\\{[^{}]*\\}").findAll(spec.substringAfter("\"$name\":[").substringBefore("}]") + "}")
            .map { it.value }.toList()

    private fun text(case: String, key: String) = Regex("\"$key\":\"?([^\",}]+)").find(case)!!.groupValues[1]

    private fun numbers(case: String, key: String): List<Double> =
        Regex("\"$key\":(\\[+[^a-z]*?\\](?=[,}]\"|\\}))").find(case)!!.groupValues[1]
            .split('[', ']', ',').filter { it.isNotEmpty() }.map { it.toDouble() }

    @Test
    fun curves_giveTheSharedResults() {
        val cases = cases("curves")
        assertEquals(9, cases.size)
        for (case in cases) {
            val curve = MotionCurve.entries.first { it.name.lowercase() == text(case, "curve") }
            val samples = numbers(case, "samples").chunked(2)
            assertEquals(8, samples.size)
            for ((time, wanted) in samples) {
                val found = ClipTiming(
                    text(case, "duration").toDouble(), text(case, "cover").toDouble(), curve, text(case, "strength").toDouble(), WakeFit.OFF, 1.5,
                ).sourceMoment(time)
                assertEquals("$case at $time", wanted, found, 1e-5)
            }
        }
    }

    @Test
    fun fitWake_givesTheSharedResults() {
        val cases = cases("fit_wake")
        assertEquals(5, cases.size)
        val edit = ClipEdit(wakeFit = WakeFit.CLIP, wakeTargetSec = 1.5)
        for (case in cases) {
            val source = text(case, "source_duration").toDouble()
            val cover = text(case, "source_cover").toDouble()
            val clip = timedClip(edit.timing(source, cover))
            assertEquals(case, text(case, "output_duration").toDouble(), clip.duration, 1e-5)
            assertEquals(case, text(case, "time_scale").toDouble(), clip.timeScale, 1e-5)
            assertEquals(case, text(case, "output_cover").toDouble(), clip.cover, 1e-5)
        }
    }

    @Test
    fun collagePanels_haveTheSharedSizes() {
        assertEquals(numbers(spec, "canvas"), listOf(StudioCanvas.WIDTH.toDouble(), StudioCanvas.HEIGHT.toDouble()))
        val cases = cases("collage")
        assertEquals(4, cases.size)
        for (case in cases) {
            val layout = CollageLayout.entries.first { it.name.lowercase() == text(case, "layout") }
            val found = placePanels(text(case, "count").toInt(), layout)
                .flatMap { listOf(it.x, it.y, it.width, it.height) }
            assertEquals(case, numbers(case, "panels"), found)
        }
    }

    @Test
    fun framing_drawsThePictureInTheSharedPlace() {
        val cases = cases("framing")
        assertEquals(6, cases.size)
        for (case in cases) {
            val (sourceWidth, sourceHeight) = numbers(case, "source")
            val (panelWidth, panelHeight) = numbers(case, "panel")
            val (x, y) = numbers(case, "offset")
            val drawn = placePicture(
                sourceWidth, sourceHeight, panelWidth, panelHeight,
                PanelFraming(text(case, "zoom").toDouble(), x, y),
                staysInside = text(case, "stays_inside").toBoolean(),
            )
            val found = listOf(drawn.x, drawn.y, drawn.width, drawn.height)
            numbers(case, "drawn").zip(found).forEach { (a, b) -> assertEquals(case, a, b, 0.001) }
        }
    }

    @Test
    fun onlyARealChangeCountsAsEdited() {
        assertFalse(ClipEdit().isEdited)
        assertFalse(ClipEdit(curve = MotionCurve.EASE_IN, strength = 0.0).isEdited)
        assertTrue(ClipEdit(curve = MotionCurve.EASE_IN, strength = 0.5).isEdited)
        assertTrue(ClipEdit(framing = PanelFraming(zoom = 0.8)).isEdited)
    }

    @Test
    fun fingersCannotPushThePictureOutOfItsPanel() {
        val moved = limitedFraming(PanelFraming(9.0, 5.0, -5.0), 1080.0, 1920.0, 438.0, 1920.0, true)
        assertEquals(ClipEdit.LIMITS.maxZoom, moved.zoom, 0.0)
        assertEquals(1.0, moved.offsetX, 0.0) // the limit of the shared edit
        assertEquals(-1.0, moved.offsetY, 1e-9)
        // At 100% a picture of the right height cannot move up or down.
        assertEquals(0.0, limitedFraming(PanelFraming(1.0, 0.0, 0.4), 1080.0, 1920.0, 438.0, 1920.0, true).offsetY, 1e-9)
    }

    @Test
    fun outputFrames_keepTheCoverFrameAndTheLength() {
        val source = (0 until 75).map { it / 30.0 }
        val copied = planOutputFrames(source, 2.5, 1.89, changesSpeed = false)
        assertEquals(source, copied.times)
        assertEquals(56 / 30.0, copied.cover, 1e-9)
        assertFalse(copied.blended)

        val curved = planOutputFrames(source, 2.5, 1.89, changesSpeed = true)
        assertEquals(56 / 30.0, curved.cover, 1e-9)
        assertEquals(150, curved.times.size)
        assertTrue(curved.blended)
        assertTrue(curved.times.zipWithNext().all { (a, b) -> b - a in 0.016..0.018 })

        assertEquals(75, planOutputFrames((0 until 30).map { it / 12.0 }, 2.5, 1.9, false).times.size)
        assertEquals(150, planOutputFrames((0 until 300).map { it / 120.0 }, 2.5, 1.9, false).times.size)
        assertEquals(0, planOutputFrames(source, 2.5, 0.0, true).coverIndex)
    }
}
