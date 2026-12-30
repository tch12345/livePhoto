package com.livephotostudio.bridge.domain

import com.livephotostudio.core.Playback
import com.livephotostudio.core.playbackPlan
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaybackTest {

    private val source = (0 until 75).map { it / 30.0 }

    @Test
    fun plans_areTheSharedOnes() {
        val spec = generateSequence(File("").absoluteFile) { it.parentFile }
            .map { File(it, "spec/adjustments.json") }.first { it.isFile }
            .readText().replace(Regex("\\s+"), "")
        val number = Regex("-?[0-9]+(?:\\.[0-9]+)?")
        val case = Regex("\\{\"playback\":\"(\\w+)\",\"length\":([0-9.]+),\"times\":(\\[[^]]*]),\"plan\":(\\[\\[.*?]])\\}")
        val cases = case.findAll(spec).toList()
        // Every example must be read, or a new one could be missed without a failure.
        assertEquals(Regex("\\{\"playback\":").findAll(spec).count(), cases.size)
        assertEquals(6, cases.size)
        for (found in cases) {
            val (id, length, times, plan) = found.destructured
            fun numbers(text: String) = number.findAll(text).map { it.value.toDouble() }.toList()
            val made = playbackPlan(Playback.entries.first { it.name.lowercase() == id }, numbers(times), length.toDouble())
            val wanted = numbers(plan).chunked(2)
            assertEquals(found.value, wanted.size, made.size)
            wanted.zip(made).forEach { (want, got) ->
                assertEquals(found.value, want[0].toInt(), got.index)
                assertEquals(found.value, want[1], got.time, 1e-6)
            }
        }
    }

    @Test
    fun aTurnedClip_keepsItsLengthAndShowsARealFrameAsTheCover() {
        val reverse = planOutputFrames(source, 2.5, 1.89, false, direction = Playback.REVERSE)
        assertEquals((74 downTo 0).toList(), reverse.order)
        source.zip(reverse.times).forEach { (a, b) -> assertEquals(a, b, 1e-9) }
        assertEquals(56, reverse.coverIndex)
        assertEquals(74 - 56, reverse.order[reverse.coverPlace])

        val bounce = planOutputFrames(source, 2.5, 1.89, false, direction = Playback.BOOMERANG)
        assertEquals((0..37).toList() + (36 downTo 0).toList(), bounce.order)
        assertEquals(74 - 56, bounce.order[bounce.coverPlace])
        assertTrue(bounce.times.last() < 2.5)
    }

    @Test
    fun theCurveComesAfterTheDirection() {
        val curved = planOutputFrames(source, 2.5, 1.89, true, direction = Playback.REVERSE)
        assertEquals(150, curved.times.size)
        assertEquals(56 / 30.0, curved.cover, 1e-9)
        assertEquals(56, curved.coverPlace)
        assertEquals(18, curved.order[curved.coverPlace])
    }

    @Test
    fun repeatedFramesAreLeftOutBeforeTheClipIsTurned() {
        val frames = (0 until 150).map { it / 60.0 }
        val repeated = frames.filterIndexed { index, _ -> index % 10 == 9 }
        val made = planOutputFrames(frames, 2.5, 1.9, false, 60.0, repeated, direction = Playback.REVERSE)
        assertEquals((134 downTo 0).toList(), made.order)
        assertEquals(made.times[made.coverIndex], made.sources[made.coverPlace], 0.0)
        assertTrue(made.cover <= 1.901 && made.cover > 1.87)
        val steps = made.times.zipWithNext { a, b -> b - a }
        assertTrue(steps.toString(), steps.all { it in 0.0175..0.0195 })
    }

    @Test
    fun directionIsAChange_exceptInACollage() {
        val video = StudioVideoInfo("a", "a.mp4", 5000, 1080, 1920, 0, 1, fps = 30.0)
        val reverse = ClipEdit(playback = Playback.REVERSE)
        assertTrue(reverse.isEdited)
        assertFalse(reverse.usesCanvas)
        assertTrue(needsEncoding(video, reverse, keepOriginal = false, hasRepeats = false, startMs = 0))
        assertFalse(needsEncoding(video, reverse, keepOriginal = true, hasRepeats = false, startMs = 0))
        assertEquals(Playback.FORWARD, reverse.copy(collageVideos = listOf(video)).direction)
    }

    @Test
    fun aMovingFingerSeesAboutTheRightMoment() {
        assertEquals(0.6, Playback.REVERSE.sourceMoment(1.9, 2.5), 1e-9)
        assertEquals(0.6, Playback.BOOMERANG.sourceMoment(1.9, 2.5), 1e-9)
        assertEquals(0.5, Playback.BOOMERANG.sourceMoment(0.5, 2.5), 1e-9)
    }

    /** A decoder that only knows which frame it wrote into which picture. */
    @Test
    fun groups_giveEveryFrameAndNeverTouchTheOneOnScreen() {
        class Picture(var frame: Int = -1)
        for (direction in listOf(Playback.REVERSE, Playback.BOOMERANG)) {
            for (count in listOf(1, 2, 3, 8, 9, 75)) {
                for (poolSize in 3..9) {
                    val order = playbackPlan(direction, (0 until count).map { it / 30.0 }, count / 30.0).map { it.index }
                    val pool = List(poolSize) { Picture() }
                    var loads = 0
                    val groups = FrameGroups(order, pool) { frames, pictures ->
                        loads += 1
                        assertEquals(frames.distinct().sorted(), frames)
                        assertEquals(frames.size, pictures.size)
                        frames.zip(pictures).forEach { (frame, picture) -> picture.frame = frame }
                    }
                    // The same steps as in VideoFrames: the next picture is read while the current one is shown.
                    var current = groups.picture(0, null)
                    for (place in order.indices) {
                        assertEquals(order[place], current.frame)
                        if (place == order.lastIndex) break
                        val upcoming = groups.picture(place + 1, current)
                        assertEquals(order[place], current.frame)
                        assertEquals(order[place + 1], upcoming.frame)
                        current = upcoming
                    }
                    assertTrue(loads <= order.size / (poolSize - 1) + 1)
                }
            }
        }
    }

    @Test
    fun largerPicturesAreHeldInSmallerNumbers() {
        assertEquals(9, FrameGroups.poolSize(884, 1920))
        assertEquals(6, FrameGroups.poolSize(1440, 2560))
        assertEquals(3, FrameGroups.poolSize(3840, 2160))
    }

    @Test
    fun thePreviewAlwaysKeepsTheMainFrame() {
        val times = (0..20).map { it / 60.0 }
        val places = previewPlaces(times, 1 / 31.0)
        assertEquals(0, places.first())
        assertEquals(20, places.last())
        assertEquals((0..20 step 2).toList(), places)
        assertEquals(listOf(0, 2, 3), previewPlaces(times.take(4), 1 / 31.0))
    }
}
