package com.livephotostudio.bridge.domain

import com.livephotostudio.core.WakeFit
import com.livephotostudio.core.CheckStatus
import com.livephotostudio.core.Verdict
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class StudioTrimPlanTest {

    @Test
    fun recommendedTrimWindow_longVideo_usesOptimal2500msAnd75PercentKeyframe() {
        val plan = recommendedTrimWindow(durationMs = 12_000L)

        assertEquals(0L, plan.startMs)
        assertEquals(2500L, plan.clipDurationMs)
        assertEquals(2500L, plan.endMs)
        assertEquals(1875L, plan.keyframeMs)
        assertEquals(1875L, plan.keyframeOffsetMs)
        assertEquals(1.875, plan.keyframeOffsetSec, 0.0001)
        assertTrue(plan.isGoldenRange)
        assertTrue(plan.isGoldenRange)
    }

    @Test
    fun recommendedTrimWindow_respectsCustomStartAndClampsNearTail() {
        val plan = recommendedTrimWindow(durationMs = 4000L, startMs = 3000L)

        assertEquals(1500L, plan.startMs)
        assertEquals(2500L, plan.clipDurationMs)
        assertEquals(4000L, plan.endMs)
        assertEquals(1500L + 1875L, plan.keyframeMs)
        assertTrue(plan.isGoldenRange)
    }

    @Test
    fun clampTrimWindow_clampsDurationTo500Through6000Ms() {
        val tooLong = clampTrimWindow(
            durationMs = 10_000L,
            startMs = 1000L,
            clipDurationMs = 9000L,
            keyframeMs = 2500L,
        )
        assertEquals(6000L, tooLong.clipDurationMs)
        assertEquals(1000L, tooLong.startMs)
        assertEquals(7000L, tooLong.endMs)
        assertEquals(2500L, tooLong.keyframeMs)
        assertFalse(tooLong.isGoldenRange)

        val tooShort = clampTrimWindow(
            durationMs = 10_000L,
            startMs = 2000L,
            clipDurationMs = 100L,
            keyframeMs = 2100L,
        )
        assertEquals(500L, tooShort.clipDurationMs)
        assertEquals(2000L, tooShort.startMs)
        assertEquals(2500L, tooShort.endMs)
        assertFalse(tooShort.isGoldenRange)
        assertFalse(tooShort.isGoldenRange)
    }

    @Test
    fun clampTrimWindow_clampsKeyframeInsideWindow() {
        val beforeStart = clampTrimWindow(
            durationMs = 8000L,
            startMs = 2000L,
            clipDurationMs = 2000L,
            keyframeMs = 500L,
        )
        assertEquals(2000L, beforeStart.keyframeMs)
        assertEquals(0L, beforeStart.keyframeOffsetMs)

        val afterEnd = clampTrimWindow(
            durationMs = 8000L,
            startMs = 2000L,
            clipDurationMs = 2000L,
            keyframeMs = 7000L,
        )
        assertEquals(4000L, afterEnd.keyframeMs)
        assertEquals(2000L, afterEnd.keyframeOffsetMs)
    }

    @Test
    fun clampTrimWindow_handlesShortAndZeroDurationVideos() {
        val shortVideo = clampTrimWindow(
            durationMs = 1200L,
            startMs = 500L,
            clipDurationMs = 2500L,
            keyframeMs = 900L,
        )
        assertEquals(0L, shortVideo.startMs)
        assertEquals(1200L, shortVideo.clipDurationMs)
        assertEquals(900L, shortVideo.keyframeMs)
        assertFalse(shortVideo.isGoldenRange)

        val tinyVideo = recommendedTrimWindow(durationMs = 320L)
        assertEquals(0L, tinyVideo.startMs)
        assertEquals(320L, tinyVideo.clipDurationMs)
        assertEquals(240L, tinyVideo.keyframeMs)
        assertFalse(tinyVideo.isGoldenRange)

        val emptyVideo = clampTrimWindow(
            durationMs = 0L,
            startMs = 100L,
            clipDurationMs = 2000L,
            keyframeMs = 500L,
        )
        assertEquals(0L, emptyVideo.clipDurationMs)
        assertEquals(0L, emptyVideo.startMs)
        assertEquals(0L, emptyVideo.keyframeMs)
        assertFalse(emptyVideo.isGoldenRange)
    }

    @Test
    fun aCondensedClipMayBeLonger() {
        val edit = ClipEdit(wakeFit = WakeFit.CLIP)
        assertEquals(6000L, ClipEdit().longestClipMs)
        assertEquals(6000L, clampTrimWindow(20_000L, 0L, 8000L, 5000L, ClipEdit().longestClipMs).clipDurationMs)
        assertEquals(8000L, clampTrimWindow(20_000L, 0L, 8000L, 6000L, edit.longestClipMs).clipDurationMs)
        assertEquals(15_000L, clampTrimWindow(20_000L, 0L, 18_000L, 6000L, edit.longestClipMs).clipDurationMs)
        // It is judged with the length it gets, so its own length is nothing to fix.
        val video = StudioVideoInfo("content://media/1", "clip.mp4", 20_000L, 1080, 1920, 0, 1L, fps = 30.0)
        val plan = clampTrimWindow(20_000L, 0L, 8000L, 6000L, edit.longestClipMs)
        val report = evaluateStudioReadiness(video, plan, edit)
        assertEquals(ClipEdit.DEFAULT_WAKE_TARGET_SEC, report.lengthSec, 1e-9)
        assertEquals(CheckStatus.PASS, report.checks.first { it.id == "duration" }.status)
        assertEquals(ClipEdit.LIMITS.wakeFps, report.written.fps, 0.0)
        assertEquals(plan, fixedTrimWindow(video, lockScreenFix(video, plan, edit, false), edit))
    }

    @Test
    fun studioVideoInfo_rotatesDisplayDimensionsCorrectly() {
        val portrait90 = StudioVideoInfo(
            uriString = "content://media/1",
            displayName = "clip.mp4",
            durationMs = 5000L,
            width = 1920,
            height = 1080,
            rotationDegrees = 90,
            fileSizeBytes = 10_000_000L,
        )
        assertEquals(1080, portrait90.displayWidth)
        assertEquals(1920, portrait90.displayHeight)
        assertEquals(90, portrait90.normalizedRotation)

        val landscape180 = portrait90.copy(rotationDegrees = 180)
        assertEquals(1920, landscape180.displayWidth)
        assertEquals(1080, landscape180.displayHeight)

        val neg270 = portrait90.copy(rotationDegrees = -90)
        assertEquals(270, neg270.normalizedRotation)
        assertEquals(1080, neg270.displayWidth)
        assertEquals(1920, neg270.displayHeight)
    }

    @Test
    fun evaluateStudioReadiness_scoresGoldenLeadIn4KAndShortClips() {
        val portrait1080 = StudioVideoInfo(
            uriString = "content://media/1",
            displayName = "smooth.mp4",
            durationMs = 6000L,
            width = 1080,
            height = 1920,
            rotationDegrees = 0,
            fileSizeBytes = 8_000_000L,
        )
        val goldenPlan = recommendedTrimWindow(durationMs = 6000L)
        val golden = evaluateStudioReadiness(portrait1080, goldenPlan)
        assertEquals(Verdict.PASS, golden.verdict)
        assertEquals(100, golden.score)

        // Cover frame too close to start (< 250ms) fails FRC lead-in check
        val earlyCoverPlan = clampTrimWindow(6000L, 0L, 2500L, 100L)
        val earlyCover = evaluateStudioReadiness(portrait1080, earlyCoverPlan)
        assertEquals(Verdict.FAIL, earlyCover.verdict)

        // A kept 4K clip moves in the Android Gallery, but only warns about the iPhone Lock Screen. An encoded one is smaller
        val video4K = portrait1080.copy(width = 2160, height = 3840)
        val report4K = evaluateStudioReadiness(video4K, goldenPlan, keepOriginal = true)
        assertEquals(Verdict.RISK, report4K.verdict)
        assertEquals(85, report4K.score)
        assertEquals(Verdict.PASS, evaluateStudioReadiness(video4K, goldenPlan).verdict)

        // At 60 fps the same 14 frames need half the time, and fewer than 24 pictures a second only warn
        val quickPlan = clampTrimWindow(6000L, 0L, 2500L, 300L)
        assertEquals(Verdict.PASS, evaluateStudioReadiness(portrait1080.copy(fps = 60.0), quickPlan).verdict)
        val slow = evaluateStudioReadiness(portrait1080.copy(fps = 15.0), goldenPlan, keepOriginal = true)
        assertEquals(Verdict.RISK, slow.verdict)
        assertEquals(75, slow.score)

        // Very short clip (< 500ms) fails
        val tinyVideo = portrait1080.copy(durationMs = 300L)
        val tinyPlan = recommendedTrimWindow(durationMs = 300L)
        val tinyReport = evaluateStudioReadiness(tinyVideo, tinyPlan)
        assertEquals(Verdict.FAIL, tinyReport.verdict)
    }

    @Test
    fun fixedTrimWindow_changesOnlyWhatMissesTheRules() {
        val video = StudioVideoInfo("content://media/1", "clip.mp4", 4000L, 1080, 1920, 0, 1L, fps = 30.0)
        fun fixed(plan: StudioTrimPlan) = fixedTrimWindow(video, lockScreenFix(video, plan, ClipEdit(), false), ClipEdit())
        assertNull(lockScreenFix(video.copy(fps = 0.0), recommendedTrimWindow(4000L), ClipEdit(), true).adaptation.fps)
        val good = clampTrimWindow(4000L, 500L, 1800L, 1500L)
        assertEquals(good, fixed(good))

        val short = fixed(clampTrimWindow(4000L, 0L, 1200L, 200L))
        assertEquals(2500L, short.clipDurationMs)
        assertEquals(1875L, short.keyframeMs)

        val atTheEnd = fixed(clampTrimWindow(4000L, 3000L, 1000L, 3900L))
        assertEquals(1500L, atTheEnd.startMs)
        assertEquals(3900L, atTheEnd.keyframeMs)
    }
}
