package com.livephotostudio.bridge.domain

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Compares the "ready for iPhone" answer with `spec/wallpaper-rules.json`, which all apps share.
 * This app does not read the frame rate and measures the lead-in in time (0.45 s is 13.5 frames at 30 fps),
 * so clips outside 24-60 fps are left out here.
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
        assertEquals(number(spec, "ideal_max_sec") * 1000, StudioTrimDefaults.MAX_CLIP_MS.toDouble(), 0.0)

        // Every example clip is on a line of its own.
        val cases = spec.lines().filter { "\"name\"" in it && "\"adjusted_fps\": null" in it }
        assertTrue("only ${cases.size} clips found", cases.size >= 16)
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
                fileSizeBytes = 1L,
            )
            val report = evaluateStudioReadiness(video, clampTrimWindow(10_000L, 0L, clipMs, keyframeMs))
            assertEquals(case, "\"not_passed\": {}" in case, report.iphoneLockScreenPass)
            compared += 1
        }
        assertTrue("only $compared clips compared", compared >= 12)
    }
}
