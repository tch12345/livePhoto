package com.livephotostudio.bridge.domain

import com.livephotostudio.bridge.domain.ClipTrim.Part
import com.livephotostudio.bridge.domain.ClipTrim.Span
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The trimmer cases of `ios-companion/Tests/WallpaperRulesCheck.swift`. */
class ClipTrimTest {

    private val trim = ClipTrim(total = 60.0, minLength = 0.5, maxLength = 6.0, fps = 30.0)
    private val clip = Span(10.0, 12.5)

    @Test
    fun everyPart_is44DpWide() {
        for (width in listOf(230f, 280f, 600f)) {
            val view = trim.closeUp(clip)
            val startX = width * ((clip.start - view.start) / view.length).toFloat()
            val endX = width * ((clip.end - view.start) / view.length).toFloat()
            val touched = (-22..width.toInt() + 22).map { ClipTrim.part(it.toFloat(), startX, endX) }
            for (part in Part.entries) assertTrue("$part at $width", touched.count { it == part } >= 44)
        }
    }

    @Test
    fun wholeVideoBar_dependsOnTheVideoOnly() {
        assertTrue(trim.hasOverview)
        assertFalse(ClipTrim(total = 1.0, minLength = 0.5, maxLength = 1.0, fps = 30.0).hasOverview)
    }

    @Test
    fun moving_staysInsideTheVideoAndTheAllowedLengths() {
        assertEquals(Span(13.0, 15.5), trim.moved(clip, Part.WINDOW, 3.0))
        assertEquals(60.0, trim.moved(clip, Part.WINDOW, 999.0).end, 0.0)
        assertEquals(0.0, trim.moved(clip, Part.WINDOW, -999.0).start, 0.0)
        assertEquals(Span(12.0, 12.5), trim.moved(clip, Part.START, 9.0))
        assertEquals(Span(10.0, 16.0), trim.moved(clip, Part.END, 9.0))
        assertEquals(301.0 / 30, trim.moved(clip, Part.START, 0.04).start, 0.0)
        assertEquals(0.0, trim.closeUp(Span(0.0, 2.5)).start, 0.0)
    }

    @Test
    fun unknownFrameRate_movesFreely() {
        assertEquals(10.04, trim.copy(fps = 0.0).moved(clip, Part.START, 0.04).start, 1e-9)
    }

    @Test
    fun times_areWrittenLikeOnTheIphone() {
        assertEquals("01:00.00", ClipTrim.timeText(59.999))
        assertEquals(listOf("4.20s", "01:04.20"), listOf(4.2, 64.2).map(ClipTrim::shortText))
    }
}
