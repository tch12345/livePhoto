package com.livephotostudio.bridge.domain

import com.livephotostudio.core.CheckStatus
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Compares the "ready for iPhone" answer with `spec/wallpaper-rules.json`, which all apps share.
 * The score differs on purpose: a too large video still moves in the Android Gallery.
 */
class WallpaperRulesTest {

    private val spec = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "spec/wallpaper-rules.json") }
        .first { it.isFile }
        .readText()

    private fun number(text: String, key: String): Double =
        Regex("\"$key\": ([0-9.]+)").find(text)!!.groupValues[1].toDouble()

    @Test
    fun iphoneAnswer_followsTheSharedRules() {
        assertEquals(number(spec, "ideal_min_sec") * 1000, StudioTrimDefaults.GOLDEN_MIN_MS.toDouble(), 0.0)
        assertEquals(number(spec, "ideal_max_sec") * 1000, StudioTrimDefaults.GOLDEN_MAX_MS.toDouble(), 0.0)

        assertEquals(number(spec, "max_mbps") * 1e6, LockScreen.LIMITS.maxBitRate, 0.0)
        assertEquals(number(spec, "encoded_mbps") * 1e6, LockScreen.LIMITS.encodedBitRate, 0.0)

        // Every example clip is on a line of its own.
        val cases = spec.lines().filter { "\"name\"" in it }
        assertTrue("only ${cases.size} clips found", cases.size >= 18)
        var compared = 0
        for (case in cases) {
            val clipMs = Math.round(number(case, "duration_sec") * 1000)
            val keyframeMs = Math.round(number(case, "keyframe_sec") * 1000)
            // The trim controls never allow these.
            if (clipMs > StudioTrimDefaults.MAX_CLIP_MS || keyframeMs > clipMs) continue
            val video = StudioVideoInfo(
                uriString = "content://media/1",
                displayName = "clip.mp4",
                durationMs = 10_000L,
                width = number(case, "width").toInt(),
                height = number(case, "height").toInt(),
                rotationDegrees = 0,
                // Of the 10 seconds above.
                fileSizeBytes = if ("\"mbps\"" in case) (number(case, "mbps") * 1e6 / 8 * 10).toLong() else 1L,
                fps = number(case, "fps"),
            )
            val report = evaluateStudioReadiness(video, clampTrimWindow(10_000L, 0L, clipMs, keyframeMs), keepOriginal = true)
            assertEquals(case, "\"not_passed\": {}" in case, report.checks.all { it.status == CheckStatus.PASS || it.id == "aspect" })
            compared += 1

            // What an encoded clip becomes.
            val written = writtenVideo(video, clipMs, ClipEdit(), keepOriginal = false)
            val size = Regex("\"resized\": \\[([0-9]+), ([0-9]+)]").find(case)?.groupValues?.drop(1)?.map { it.toInt() }
            assertEquals(case, size ?: listOf(video.width, video.height), listOf(written.width, written.height))
            val rate = if ("\"adjusted_fps\": null" in case) video.fps else number(case, "adjusted_fps")
            assertEquals(case, rate, written.fps, 0.0)
        }
        assertTrue("only $compared clips compared", compared >= 14)
    }
}
