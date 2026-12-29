package com.livephotostudio.bridge.domain

import java.util.Locale
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** The arithmetic of the trimmer, the same as `ClipTrim.swift` in the iPhone app. Times are in seconds. */
data class ClipTrim(
    val total: Double,
    val minLength: Double,
    val maxLength: Double,
    /** 0 when the frame rate is not known. */
    val fps: Double,
) {
    enum class Part { START, END, WINDOW }

    data class Span(val start: Double, val end: Double) {
        val length: Double get() = end - start
    }

    /** Whether the bar with the whole video is shown. It depends on the video only: a bar that comes and goes with
     *  the length moves the page under the finger. */
    val hasOverview: Boolean get() = closeUp(Span(0.0, minLength)).length < total - 0.05

    private fun snapped(time: Double): Double = if (fps > 0) (time * fps).roundToInt() / fps else time

    /** [span] after moving one part by [delta]. Lands on a frame and never leaves the video or the allowed lengths. */
    fun moved(span: Span, part: Part, delta: Double): Span = when (part) {
        Part.START -> span.copy(
            start = min(max(snapped(span.start + delta), max(0.0, span.end - maxLength)), max(0.0, span.end - minLength)),
        )
        Part.END -> span.copy(
            end = max(
                min(snapped(span.end + delta), min(total, span.start + maxLength)),
                min(total, span.start + minLength),
            ),
        )
        Part.WINDOW -> {
            val start = min(max(snapped(span.start + delta), 0.0), max(0.0, total - span.length))
            Span(start, start + span.length)
        }
    }

    /** The part of the video the trimmer shows: the clip fills a little under half of it, so both handles and the bar
     *  between them stay easy to grab in a video of any length. [zoom] narrows the window up to 4x. */
    fun closeUp(span: Span, zoom: Double = 1.0): Span {
        val scale = zoom.coerceIn(1.0, 4.0)
        val baseWidth = min(total, span.length * 2.2)
        val width = min(total, max(span.length * 1.15, baseWidth / scale))
        val start = min(max((span.start + span.end - width) / 2, 0.0), total - width)
        return Span(start, start + width)
    }

    companion object {
        /** A handle can be touched this far (dp) to each side, so its target is always 44 dp wide. */
        const val REACH = 22f
        const val NUDGE_STEP = 0.1

        /** What a touch at [x] takes hold of. A handle wins over the bar between the handles. */
        fun part(x: Float, startX: Float, endX: Float): Part? {
            val inside = min(REACH, (endX - startX) / 2)
            if (x < startX + inside && abs(x - startX) <= REACH) return Part.START
            if (x > endX - inside && abs(x - endX) <= REACH) return Part.END
            return if (x in startX..endX) Part.WINDOW else null
        }

        /** [view] moved just far enough to keep the clip visible, or widened when the clip no longer fits. */
        fun following(span: Span, view: Span): Span = when {
            span.length >= view.length -> span
            span.start < view.start -> Span(span.start, span.start + view.length)
            span.end > view.end -> Span(span.end - view.length, span.end)
            else -> view
        }

        /** "4.20s", or "01:04.20" from one minute on. */
        fun shortText(seconds: Double): String =
            if (seconds < 59.995) String.format(Locale.US, "%.2fs", max(0.0, seconds)) else timeText(seconds)

        fun timeText(seconds: Double): String {
            val hundredths = (max(0.0, seconds) * 100).roundToInt()
            return String.format(Locale.US, "%02d:%02d.%02d", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
        }
    }
}
