package com.livephotostudio.bridge.domain

import com.livephotostudio.core.FrameMotion
import com.livephotostudio.core.RuleCheck
import com.livephotostudio.core.FrameChange
import com.livephotostudio.core.analyzeMotion
import com.livephotostudio.core.CheckStatus
import com.livephotostudio.core.PanelFraming
import com.livephotostudio.core.Verdict
import com.livephotostudio.core.enlargedSize
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Compares the repair of stuttering and small clips with `spec/clip-repair.json`, which all apps share. */
class ClipRepairTest {

    private val spec = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "spec/clip-repair.json") }
        .first { it.isFile }
        .readText()
        .replace(Regex("\\s+"), "")

    private fun text(part: String, key: String) = Regex("\"$key\":\"?([^\",}]+)").find(part)!!.groupValues[1]

    private fun list(part: String, key: String): List<Int>? =
        Regex("\"$key\":\\[([0-9,]*)]").find(part)?.groupValues?.get(1)?.split(',')?.filter { it.isNotEmpty() }?.map { it.toInt() }

    private fun change(name: String) = spec.substringAfter("\"$name\":{").substringBefore("}").let {
        FrameChange(text(it, "mean").toDouble(), text(it, "peak").toDouble())
    }

    private val moved = change("moved")
    private val copied = change("copied")

    private fun status(name: String) = CheckStatus.valueOf(name.uppercase())

    @Test
    fun motion_findsTheSharedRepeats() {
        val cases = spec.substringAfter("\"motion\":[").substringBefore("\"received\"").split("{\"name\":").drop(1)
        assertEquals(6, cases.size)
        for (case in cases) {
            val changes = text(case, "changes").map { if (it == '1') moved else copied }
            val motion = analyzeMotion(changes, text(case, "fps").toDouble())
            assertEquals(case, list(case, "repeated"), motion.repeated)
            assertEquals(case, status(text(case, "status")), motion.status)
            assertEquals(changes.size + 1, motion.totalFrames)
            val report = evaluateStudioReadiness(video(1080, 1920, 30.0), recommendedTrimWindow(4000L), keepOriginal = true, motion = motion)
            assertEquals(case, 100 - text(spec, text(case, "status")).toInt(), report.score)
            if ("\"smoothed\":null" in case) {
                assertNull(case, motion.smoothed)
            } else {
                val smoothed = case.substringAfter("\"smoothed\":")
                assertEquals(case, status(text(smoothed, "status")), motion.smoothed!!.status)
                assertEquals(case, text(smoothed, "fps").toDouble(), motion.smoothed!!.fps, 0.05)
            }
        }
    }

    @Test
    fun motion_countsHardCuts() {
        val changes = List(60) { moved }.toMutableList()
        changes[20] = FrameChange(40.0, 200.0)
        assertEquals(CheckStatus.WARN, analyzeMotion(changes, 30.0).status)
        changes[40] = FrameChange(40.0, 200.0)
        assertEquals(CheckStatus.FAIL, analyzeMotion(changes, 30.0).status)
        assertEquals(2, analyzeMotion(changes, 30.0).jumps)
    }

    @Test
    fun smallVideos_getTheSharedSizeAndCurve() {
        val cases = spec.substringAfter("\"small\":[").substringBefore("\"small_strength\"").split("{\"width\":").drop(1).map { "\"width\":$it" }
        assertEquals(4, cases.size)
        for (case in cases) {
            val (width, height) = text(case, "width").toInt() to text(case, "height").toInt()
            val wanted = list(case, "enlarged")?.let { PixelSize(it[0], it[1]) }
            assertEquals(case, wanted, enlargedSize(width, height)?.let(::PixelSize))
            val video = video(width, height, 30.0)
            assertEquals(wanted != null, isSmallVideo(video, ClipEdit()))
            // Only a smoothed clip is enlarged. One on the canvas already has the size of the Lock Screen.
            val curve = writtenVideo(video, 2500L, ClipEdit(strength = ClipEdit.LIMITS.smoothStrength), keepOriginal = false)
            assertEquals(wanted ?: PixelSize(width, height), PixelSize(curve.width, curve.height))
            assertEquals(60.0, curve.fps, 0.0)
            assertEquals(width, writtenVideo(video, 2500L, ClipEdit(), keepOriginal = false).width)
            assertFalse(isSmallVideo(video, ClipEdit(framing = PanelFraming(0.8))))
        }
        assertEquals(text(spec, "small_strength").toDouble(), ClipEdit.LIMITS.smoothStrength, 0.0)
    }

    private fun video(width: Int, height: Int, fps: Double) =
        StudioVideoInfo("content://media/1", "clip.mp4", 4000L, width, height, 0, 1L, fps = fps)

    @Test
    fun repeatedFrames_areLeftOutAndTheRestSpacedAroundTheCover() {
        // Every tenth picture of 60 a second repeats: 54 real ones are left.
        val source = (0 until 150).map { it / 60.0 }
        val repeated = (10 until 150 step 10).map { it / 60.0 }
        val frames = planOutputFrames(source, 2.5, 1.9, changesSpeed = false, knownFps = 60.0, repeated = repeated)
        assertEquals(136, frames.times.size)
        assertEquals(source.last { it <= 1.901 && it !in repeated }, frames.cover, 1e-9)
        assertFalse(frames.blended)
        assertEquals(frames.times, frames.sources)
        val steps = frames.times.zipWithNext().map { (a, b) -> b - a }
        assertTrue("$steps", steps.all { it in 0.0180..0.0190 })

        // In a collage every video has its own times, so they meet at 60 fps, and the main frame stays a real one.
        val collage = planOutputFrames(source, 2.5, 1.9, false, 60.0, repeated, meets = true)
        assertEquals(150.0, collage.times.size.toDouble(), 1.0)
        assertTrue(collage.blended && collage.cover in collage.sources)

        // 12 pictures a second become 30, with mixed pictures between the real ones.
        val slow = planOutputFrames(source, 2.5, 1.9, false, 60.0, source.filterIndexed { index, _ -> index % 5 != 0 })
        assertEquals(30, slow.sources.size)
        assertEquals(75, slow.times.size)
        assertTrue(slow.blended)
    }

    @Test
    fun onlyClipsThatNeedItAreEncoded() {
        val fine = video(1080, 1920, 30.0)
        assertFalse(needsEncoding(fine, ClipEdit(), keepOriginal = false, hasRepeats = false, startMs = 0))
        assertTrue(needsEncoding(fine, ClipEdit(), keepOriginal = false, hasRepeats = true, startMs = 0))
        assertTrue(needsEncoding(video(2160, 3840, 30.0), ClipEdit(), keepOriginal = false, hasRepeats = false, startMs = 0))
        assertTrue(needsEncoding(video(1080, 1920, 120.0), ClipEdit(), keepOriginal = false, hasRepeats = false, startMs = 0))
        // 43 Mbit/s: iOS cannot load the movie it makes from it.
        val heavy = fine.copy(fileSizeBytes = 43_000L * fine.durationMs / 8)
        assertTrue(needsEncoding(heavy, ClipEdit(), keepOriginal = false, hasRepeats = false, startMs = 0))
        assertFalse(needsEncoding(heavy, ClipEdit(), keepOriginal = true, hasRepeats = false, startMs = 0))
        // A copy would begin at an earlier key frame, so the clip would be longer than chosen.
        assertTrue(needsEncoding(fine, ClipEdit(), keepOriginal = false, hasRepeats = false, startMs = 1_500))
        assertFalse(needsEncoding(fine, ClipEdit(), keepOriginal = true, hasRepeats = false, startMs = 1_500))
        // A file that does not say its frame rate is not changed because of it.
        assertFalse(needsEncoding(video(1080, 1920, 0.0), ClipEdit(), keepOriginal = false, hasRepeats = false, startMs = 0))
        val large = video(2160, 3840, 120.0)
        assertFalse(needsEncoding(large, ClipEdit(strength = 0.5), keepOriginal = true, hasRepeats = true, startMs = 0))
        assertEquals(large, writtenVideo(large, 2500L, ClipEdit(strength = 0.5), keepOriginal = true))
    }

    @Test
    fun report_countsRepeatsOnlyWhenTheyStay() {
        val plan = clampTrimWindow(4000L, 0L, 2500L, 1900L)
        fun report(motion: FrameMotion, keep: Boolean) = evaluateStudioReadiness(video(1080, 1920, 60.0), plan, ClipEdit(), keep, motion)
        val motion = analyzeMotion(List(149) { if (it % 10 == 9) copied else moved }, 60.0)
        val repaired = report(motion, keep = false)
        assertEquals(Verdict.PASS, repaired.verdict)
        assertEquals(RuleCheck("motion", CheckStatus.PASS), repaired.checks.last())
        assertEquals(Verdict.RISK, report(motion, keep = true).verdict)
        assertEquals(Verdict.FAIL, report(analyzeMotion(List(149) { copied }, 60.0), keep = false).verdict)
    }

    @Test
    fun brightnessGrid_averagesEveryPixel() {
        // One bright pixel in each block of 4x4, never the first one.
        val grid = BrightnessGrid.of(320, 180) { y, line -> line.indices.forEach { line[it] = if (y % 4 == 2 && it % 4 == 3) -1 else 0 } }!!
        assertEquals(80 * 45, grid.size)
        assertTrue(grid.all { it == 255f / 16 })
        val change = BrightnessGrid.change(grid, FloatArray(grid.size) { if (it == 7) grid[it] + 10 else grid[it] })
        assertEquals(10.0, change.peak, 1e-4)
        assertEquals(10.0 / 3600, change.mean, 1e-6)
        assertNull(BrightnessGrid.of(79, 45) { _, _ -> })
    }

    @Test
    fun averageRate_isCountedFromTheFrames() {
        fun times(count: Int, fps: Double) = (0 until count).map { Math.round(it * 1e6 / fps) }
        assertEquals(24.0, averageRate(times(100, 24.0), isWhole = true), 0.0)
        assertEquals(23.976, averageRate(times(300, 24000 / 1001.0), isWhole = false), 0.0)
        // Stored in decoding order and cut off: two of the last pictures are missing between the others.
        val cut = times(303, 30.0).filterIndexed { index, _ -> index != 300 && index != 301 }.shuffled(java.util.Random(1))
        assertEquals(30.0, averageRate(cut, isWhole = false), 0.0)
        assertEquals(0.0, averageRate(listOf(0L), isWhole = true), 0.0)
    }

    @Test
    fun `a finished photo is judged with its whole video`() {
        val video = StudioVideoInfo("", "p.jpg", 2500L, 1080, 1920, 0, 0L, fps = 30.0)
        assertEquals(Verdict.PASS, checkFinishedPhoto(video, 1_900_000L, null).report.verdict)
        // The main frame comes too early for the iPhone.
        assertEquals(Verdict.FAIL, checkFinishedPhoto(video, 100_000L, null).report.verdict)
        // A photo that does not name its main frame shows the middle one.
        assertEquals(1250L, checkFinishedPhoto(video, -1L, null).plan.keyframeMs)
        // A Samsung photo is often longer than the Lock Screen plays.
        assertEquals(Verdict.RISK, checkFinishedPhoto(video.copy(durationMs = 3400L), 1_900_000L, null).report.verdict)
    }
}
