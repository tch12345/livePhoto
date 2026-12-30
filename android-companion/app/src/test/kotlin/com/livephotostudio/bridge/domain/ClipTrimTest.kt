package com.livephotostudio.bridge.domain

import com.livephotostudio.core.TrimClip
import com.livephotostudio.core.TrimPart
import com.livephotostudio.core.TrimPlaces
import com.livephotostudio.core.TrimRange
import com.livephotostudio.core.trimMoved
import com.livephotostudio.core.trimPartAt
import com.livephotostudio.core.trimStepped
import com.livephotostudio.core.trimViewShowing
import com.livephotostudio.core.TrimView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** That the trimmer reaches the Rust core. The arithmetic itself is tested in `crates/livephoto-core/src/trim.rs`. */
class ClipTrimTest {

    private val range = TrimRange(total = 60.0, minLength = 0.5, maxLength = 6.0, fps = 30.0)
    private val clip = TrimClip(10.0, 12.5, 12.0)

    @Test
    fun everyPart_is44DpWide() {
        val places = TrimPlaces(start = 100.0, end = 300.0, cover = 230.0)
        val touched = (0..400).map { trimPartAt(places, it.toDouble(), onGrip = false) }
        for (part in listOf(TrimPart.START, TrimPart.END, TrimPart.WINDOW)) assertTrue("$part", touched.count { it == part } >= 44)
        // On the pictures the main frame leaves room for the clip. Its grip below them is large enough.
        assertTrue((0..400).count { trimPartAt(places, it.toDouble(), onGrip = true) == TrimPart.COVER } >= 44)
    }

    @Test
    fun moving_staysInsideTheVideoAndTheAllowedLengths() {
        assertEquals(TrimClip(13.0, 15.5, 15.0), trimMoved(range, clip, TrimPart.WINDOW, 3.0))
        assertEquals(60.0, trimMoved(range, clip, TrimPart.WINDOW, 999.0).end, 1e-9)
        assertEquals(16.0, trimMoved(range, clip, TrimPart.END, 9.0).end, 1e-9)
        assertEquals(12.5, trimMoved(range, clip, TrimPart.COVER, 9.0).cover, 1e-9)
    }

    @Test
    fun oneFrame_movesOnlyThatPart() {
        for (part in listOf(TrimPart.START, TrimPart.END, TrimPart.COVER)) {
            val next = trimStepped(range, clip, part, -1)
            assertEquals(clip.timeOf(part) - 1 / 30.0, next.timeOf(part), 1e-9)
        }
    }

    @Test
    fun view_staysWhereItIsWhileTheHandleIsVisible() {
        val view = TrimView(5.0, 20.0)
        assertEquals(view, trimViewShowing(view, 12.0, 60.0))
    }

    @Test
    fun times_areWrittenLikeOnTheIphone() {
        assertEquals("01:00.00", ClipTrim.timeText(59.999))
        assertEquals(listOf("4.20s", "01:04.20"), listOf(4.2, 64.2).map(ClipTrim::shortText))
    }
}
