package com.livephotostudio.bridge.domain

import com.livephotostudio.core.TrimClip
import com.livephotostudio.core.TrimPart
import java.util.Locale
import kotlin.math.max
import kotlin.math.roundToInt

/** How the trimmer writes a time. Its arithmetic is `trim.rs` in the Rust core. */
object ClipTrim {
    /** "4.20s", or "01:04.20" from one minute on. */
    fun shortText(seconds: Double): String =
        if (seconds < 59.995) String.format(Locale.US, "%.2fs", max(0.0, seconds)) else timeText(seconds)

    fun timeText(seconds: Double): String {
        val hundredths = (max(0.0, seconds) * 100).roundToInt()
        return String.format(Locale.US, "%02d:%02d.%02d", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
    }
}

val TrimClip.length: Double get() = end - start

fun TrimClip.timeOf(part: TrimPart): Double = when (part) {
    TrimPart.START, TrimPart.WINDOW -> start
    TrimPart.END -> end
    TrimPart.COVER -> cover
}

/** The chosen clip on the clock of the video. */
fun StudioTrimPlan.trimClip() = TrimClip(startMs / 1000.0, endMs / 1000.0, keyframeMs / 1000.0)
