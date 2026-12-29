package com.livephotostudio.bridge.domain

import kotlin.math.roundToInt

data class PixelSize(val width: Int, val height: Int) {
    override fun toString(): String = "$width×$height"
}

/** What the iPhone Lock Screen can move. The same limits in every app, tested with `spec/wallpaper-rules.json`. */
object LockScreen {
    const val MIN_FPS = 24.0
    const val MAX_FPS = 60.0
    const val TARGET_FPS = 30.0

    /** iOS refuses to load the movie it makes from a clip above this. See `LOCK_SCREEN_MAX_BIT_RATE` in wallpaper.rs. */
    const val MAX_BIT_RATE = 32_000_000.0
    const val ENCODED_BIT_RATE = 24_000_000

    /** A video that does not tell its size is not blamed. */
    fun isTooHeavy(video: StudioVideoInfo): Boolean =
        video.durationMs > 0 && video.fileSizeBytes * 8000.0 / video.durationMs > MAX_BIT_RATE

    /** The curve a small video starts with. Slower movement before the main frame is easier for the iPhone. */
    const val SMALL_VIDEO_STRENGTH = 0.4

    /** A shaky 360×480 clip failed at its own size even when slowed, and passed at 720×960. */
    private const val SMALLEST_LONG_SIDE = 960

    private fun longestSide(width: Int, height: Int) = if (width * 4 < height * 3) 1920 else 2208

    private fun scaled(width: Int, height: Int, longSide: Int): PixelSize {
        val scale = longSide.toDouble() / maxOf(width, height)
        fun even(side: Int) = maxOf(2, (side * scale / 2).roundToInt() * 2)
        return PixelSize(even(width), even(height))
    }

    /** The smaller size for a video that is too large, or null when it fits. */
    fun smallerSize(width: Int, height: Int): PixelSize? {
        val limit = longestSide(width, height)
        return if (width > 0 && height > 0 && maxOf(width, height) > limit) scaled(width, height, limit) else null
    }

    /** The larger size for a video that is too small, or null when it is large enough. */
    fun enlargedSize(width: Int, height: Int): PixelSize? =
        if (width > 0 && height > 0 && maxOf(width, height) < SMALLEST_LONG_SIDE) scaled(width, height, SMALLEST_LONG_SIDE) else null

    /** The frame rate a clip has to get, or null when it is fine or not known. */
    fun adjustedFps(fps: Double): Double? = when {
        fps <= 0.0 -> null
        fps < MIN_FPS -> TARGET_FPS
        fps > MAX_FPS + 0.5 -> MAX_FPS
        else -> null
    }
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
