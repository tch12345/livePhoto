package com.livephotostudio.bridge.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
        assertEquals(MotionDurationGrade.GOLDEN, plan.durationGrade)
        assertTrue(plan.isGoldenRange)
    }

    @Test
    fun recommendedTrimWindow_respectsCustomStartAndClampsNearTail() {
        val plan = recommendedTrimWindow(durationMs = 4000L, startMs = 3000L)

        assertEquals(1500L, plan.startMs)
        assertEquals(2500L, plan.clipDurationMs)
        assertEquals(4000L, plan.endMs)
        assertEquals(1500L + 1875L, plan.keyframeMs)
        assertEquals(MotionDurationGrade.GOLDEN, plan.durationGrade)
    }

    @Test
    fun clampTrimWindow_clampsDurationTo500Through3000Ms() {
        val tooLong = clampTrimWindow(
            durationMs = 10_000L,
            startMs = 1000L,
            clipDurationMs = 6000L,
            keyframeMs = 2500L,
        )
        assertEquals(3000L, tooLong.clipDurationMs)
        assertEquals(1000L, tooLong.startMs)
        assertEquals(4000L, tooLong.endMs)
        assertEquals(2500L, tooLong.keyframeMs)
        assertEquals(MotionDurationGrade.GOLDEN, tooLong.durationGrade)

        val tooShort = clampTrimWindow(
            durationMs = 10_000L,
            startMs = 2000L,
            clipDurationMs = 100L,
            keyframeMs = 2100L,
        )
        assertEquals(500L, tooShort.clipDurationMs)
        assertEquals(2000L, tooShort.startMs)
        assertEquals(2500L, tooShort.endMs)
        assertEquals(MotionDurationGrade.SHORT, tooShort.durationGrade)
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
        assertEquals(MotionDurationGrade.SHORT, shortVideo.durationGrade)

        val tinyVideo = recommendedTrimWindow(durationMs = 320L)
        assertEquals(0L, tinyVideo.startMs)
        assertEquals(320L, tinyVideo.clipDurationMs)
        assertEquals(240L, tinyVideo.keyframeMs)
        assertEquals(MotionDurationGrade.TOO_SHORT, tinyVideo.durationGrade)

        val emptyVideo = clampTrimWindow(
            durationMs = 0L,
            startMs = 100L,
            clipDurationMs = 2000L,
            keyframeMs = 500L,
        )
        assertEquals(0L, emptyVideo.clipDurationMs)
        assertEquals(0L, emptyVideo.startMs)
        assertEquals(0L, emptyVideo.keyframeMs)
        assertEquals(MotionDurationGrade.TOO_SHORT, emptyVideo.durationGrade)
    }

    @Test
    fun classifyMotionDuration_matchesGoldenAndShortBoundaries() {
        assertEquals(MotionDurationGrade.TOO_SHORT, classifyMotionDuration(499L))
        assertEquals(MotionDurationGrade.SHORT, classifyMotionDuration(500L))
        assertEquals(MotionDurationGrade.SHORT, classifyMotionDuration(1499L))
        assertEquals(MotionDurationGrade.GOLDEN, classifyMotionDuration(1500L))
        assertEquals(MotionDurationGrade.GOLDEN, classifyMotionDuration(2500L))
        assertEquals(MotionDurationGrade.GOLDEN, classifyMotionDuration(3000L))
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
        assertEquals(MotionPassVerdict.PASS, golden.verdict)
        assertEquals(100, golden.score)
        assertTrue(golden.androidGalleryPass)
        assertTrue(golden.iphoneLockScreenPass)

        // Cover frame too close to start (< 250ms) fails FRC lead-in check
        val earlyCoverPlan = clampTrimWindow(6000L, 0L, 2500L, 100L)
        val earlyCover = evaluateStudioReadiness(portrait1080, earlyCoverPlan)
        assertEquals(MotionPassVerdict.FAIL, earlyCover.verdict)
        assertFalse(earlyCover.iphoneLockScreenPass)
        assertTrue(earlyCover.androidGalleryPass)

        // 4K clip passes Android Gallery, but flags CAUTION for iPhone Lock Screen
        val video4K = portrait1080.copy(width = 2160, height = 3840)
        val report4K = evaluateStudioReadiness(video4K, goldenPlan)
        assertEquals(MotionPassVerdict.CAUTION, report4K.verdict)
        assertEquals(85, report4K.score)
        assertTrue(report4K.androidGalleryPass)
        assertFalse(report4K.iphoneLockScreenPass)

        // At 60 fps the same 14 frames need half the time, and fewer than 24 pictures a second only warn
        val quickPlan = clampTrimWindow(6000L, 0L, 2500L, 300L)
        assertEquals(MotionPassVerdict.PASS, evaluateStudioReadiness(portrait1080.copy(fps = 60.0), quickPlan).verdict)
        val slow = evaluateStudioReadiness(portrait1080.copy(fps = 15.0), goldenPlan)
        assertEquals(MotionPassVerdict.CAUTION, slow.verdict)
        assertEquals(75, slow.score)

        // Very short clip (< 500ms) fails both platforms
        val tinyVideo = portrait1080.copy(durationMs = 300L)
        val tinyPlan = recommendedTrimWindow(durationMs = 300L)
        val tinyReport = evaluateStudioReadiness(tinyVideo, tinyPlan)
        assertEquals(MotionPassVerdict.FAIL, tinyReport.verdict)
        assertFalse(tinyReport.androidGalleryPass)
        assertFalse(tinyReport.iphoneLockScreenPass)
    }

    @Test
    fun fixedTrimWindow_changesOnlyWhatMissesTheRules() {
        val video = StudioVideoInfo("content://media/1", "clip.mp4", 4000L, 1080, 1920, 0, 1L, fps = 30.0)
        val good = clampTrimWindow(4000L, 500L, 1800L, 1500L)
        assertEquals(good, fixedTrimWindow(video, good))

        val short = fixedTrimWindow(video, clampTrimWindow(4000L, 0L, 1200L, 200L))
        assertEquals(2500L, short.clipDurationMs)
        assertEquals(1875L, short.keyframeMs)

        val atTheEnd = fixedTrimWindow(video, clampTrimWindow(4000L, 3000L, 1000L, 3900L))
        assertEquals(1500L, atTheEnd.startMs)
        assertEquals(3900L, atTheEnd.keyframeMs)
    }
}
