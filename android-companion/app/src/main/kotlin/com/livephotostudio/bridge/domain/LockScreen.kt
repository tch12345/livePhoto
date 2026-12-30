package com.livephotostudio.bridge.domain

import com.livephotostudio.core.ClipFacts
import com.livephotostudio.core.LockScreenLimits
import com.livephotostudio.core.VideoSize
import com.livephotostudio.core.lockScreenLimits
import com.livephotostudio.core.neededAdaptation
import kotlin.math.roundToInt

data class PixelSize(val width: Int, val height: Int) {
    constructor(size: VideoSize) : this(size.width, size.height)

    override fun toString(): String = "$width×$height"
}

/** What the iPhone Lock Screen can move. The rules are in the Rust core (`wallpaper.rs`). */
object LockScreen {
    val LIMITS: LockScreenLimits = lockScreenLimits()

    /** The frame rate a clip has to get, or null when it is fine or not known. */
    fun adjustedFps(fps: Double): Double? = neededAdaptation(ClipFacts(0, 0, fps, 0.0, 0L, true)).fps
}

/**
 * Pictures a second, from the times (µs) of the first frames in any order. [isWhole] is false when more frames follow:
 * frames are stored in decoding order, so some of the last ones can be missing between the others.
 */
fun averageRate(timesUs: List<Long>, isWhole: Boolean): Double {
    val times = timesUs.sorted().let { if (isWhole) it else it.dropLast(16) }
    if (times.size < 2 || times.last() <= times.first()) return 0.0
    // Rounded, so 24 pictures a second do not become 23.9999.
    return ((times.size - 1) * 1e9 / (times.last() - times.first())).roundToInt() / 1000.0
}
