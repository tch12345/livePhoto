package com.livephotostudio.bridge.domain

import java.util.Locale
import kotlin.math.roundToLong

/**
 * Pure Kotlin domain models and trim/duration math for the standalone on-device Motion Photo Studio.
 * Contains zero Android framework imports so all logic is verified by fast JVM unit tests.
 */
object StudioTrimDefaults {
    const val MIN_CLIP_MS: Long = 500L
    const val GOLDEN_MIN_MS: Long = 1500L
    const val RECOMMENDED_CLIP_MS: Long = 2500L
    const val MAX_CLIP_MS: Long = 3000L
    const val RECOMMENDED_KEYFRAME_RATIO: Double = 0.75
}

enum class MotionDurationGrade {
    GOLDEN,
    SHORT,
    TOO_SHORT,
}

enum class MotionPassVerdict {
    PASS,
    CAUTION,
    FAIL,
}

enum class StudioCheckStatus {
    PASS,
    WARN,
    FAIL,
}

enum class StudioCheckId {
    DURATION,
    FRAME_RATE,
    MAIN_FRAME,
    COVER_LEADIN,
    IPHONE_RESOLUTION,
    DATA_RATE,
    CONDENSE,
    MOTION,
}

data class StudioReadinessCheck(
    val id: StudioCheckId,
    val status: StudioCheckStatus,
)

data class StudioReadinessReport(
    val verdict: MotionPassVerdict,
    val score: Int,
    val androidGalleryPass: Boolean,
    val iphoneLockScreenPass: Boolean,
    val checks: List<StudioReadinessCheck>,
) {
    /** The report with the measured smoothness. [repaired] clips are written without their repeated frames. */
    fun adding(motion: FrameMotion, repaired: Boolean): StudioReadinessReport {
        val status = motion.smoothed?.status.takeIf { repaired } ?: motion.status
        return copy(
            score = maxOf(0, score - FrameMotion.penalty(status)),
            verdict = when {
                status == StudioCheckStatus.FAIL -> MotionPassVerdict.FAIL
                status == StudioCheckStatus.WARN && verdict == MotionPassVerdict.PASS -> MotionPassVerdict.CAUTION
                else -> verdict
            },
            iphoneLockScreenPass = iphoneLockScreenPass && status == StudioCheckStatus.PASS,
            checks = checks + StudioReadinessCheck(StudioCheckId.MOTION, status),
        )
    }

    fun addingCondense(speed: Double): StudioReadinessReport {
        val status = when {
            speed > 8.0 -> StudioCheckStatus.FAIL
            speed > 4.0 -> StudioCheckStatus.WARN
            else -> StudioCheckStatus.PASS
        }
        val penalty = when (status) {
            StudioCheckStatus.FAIL -> 40
            StudioCheckStatus.WARN -> 15
            StudioCheckStatus.PASS -> 0
        }
        return copy(
            score = maxOf(0, score - penalty),
            verdict = when {
                status == StudioCheckStatus.FAIL -> MotionPassVerdict.FAIL
                status == StudioCheckStatus.WARN && verdict == MotionPassVerdict.PASS -> MotionPassVerdict.CAUTION
                else -> verdict
            },
            iphoneLockScreenPass = iphoneLockScreenPass && status != StudioCheckStatus.FAIL,
            checks = checks + StudioReadinessCheck(StudioCheckId.CONDENSE, status),
        )
    }
}

data class StudioVideoInfo(
    val uriString: String,
    val displayName: String,
    val durationMs: Long,
    val width: Int,
    val height: Int,
    val rotationDegrees: Int,
    val fileSizeBytes: Long,
    /** Average pictures a second, 0 when the file does not say. */
    val fps: Double = 0.0,
    val codec: String = "",
    val isHdr: Boolean = false,
    val hasAudio: Boolean = false,
    /** Where and with what it was filmed, as far as the file says it. */
    val source: SourceInfo = SourceInfo(),
    /** How the user turned it. The file itself does not know about it. */
    val turn: Turn = Turn(),
) {
    val normalizedRotation: Int
        get() = ((rotationDegrees % 360) + 360) % 360

    private val swapsSides: Boolean
        get() = (normalizedRotation == 90 || normalizedRotation == 270) != turn.swapsSides

    val displayWidth: Int
        get() = if (swapsSides) height else width

    val displayHeight: Int
        get() = if (swapsSides) width else height

    val aspectRatio: Float
        get() = if (displayHeight > 0 && displayWidth > 0) {
            displayWidth.toFloat() / displayHeight.toFloat()
        } else {
            16f / 9f
        }
}

data class StudioTrimPlan(
    val videoDurationMs: Long,
    val startMs: Long,
    val clipDurationMs: Long,
    val keyframeMs: Long,
    val durationGrade: MotionDurationGrade,
) {
    val endMs: Long get() = startMs + clipDurationMs

    val keyframeOffsetMs: Long get() = (keyframeMs - startMs).coerceIn(0L, clipDurationMs)

    val keyframeOffsetSec: Double get() = keyframeOffsetMs / 1000.0

    val isGoldenRange: Boolean get() = durationGrade == MotionDurationGrade.GOLDEN
}

data class StudioCreatedResult(
    val historyId: String,
    val filename: String,
    val contentUri: String,
    val localCopyPath: String,
    val relativePath: String,
    val fileSizeBytes: Long,
    val videoPayloadBytes: Int,
    val durationMs: Long,
    val width: Int,
    val height: Int,
    val keyframeOffsetMs: Long,
    val readinessScore: Int = 100,
    val passVerdict: MotionPassVerdict = MotionPassVerdict.PASS,
    /** false when the video was copied as it is. */
    val encoded: Boolean = false,
)

enum class RecentItemSource {
    STUDIO_CREATED,
    RECEIVED_FROM_REMOTE,
}

data class RecentHistoryItem(
    val id: String,
    val createdAtEpochMs: Long,
    val filename: String,
    val contentUri: String,
    val localCopyPath: String?,
    val width: Int,
    val height: Int,
    val durationMs: Long,
    val fileSizeBytes: Long,
    val source: RecentItemSource,
    val hasSamsungSeft: Boolean = true,
    val readinessScore: Int = 100,
    val passVerdict: MotionPassVerdict = MotionPassVerdict.PASS,
)

/**
 * Classifies a clip duration against the golden Motion Photo / Lock Screen range (1500..3000 ms).
 */
fun classifyMotionDuration(clipDurationMs: Long): MotionDurationGrade = when {
    clipDurationMs in StudioTrimDefaults.GOLDEN_MIN_MS..StudioTrimDefaults.MAX_CLIP_MS -> {
        MotionDurationGrade.GOLDEN
    }
    clipDurationMs >= StudioTrimDefaults.MIN_CLIP_MS -> {
        MotionDurationGrade.SHORT
    }
    else -> {
        MotionDurationGrade.TOO_SHORT
    }
}

/**
 * Pure math helper clamping start, duration (500..3000 ms when video allows), and cover keyframe
 * inside `[startMs, endMs]`.
 */
fun clampTrimWindow(
    durationMs: Long,
    startMs: Long,
    clipDurationMs: Long,
    keyframeMs: Long,
): StudioTrimPlan {
    val safeDuration = durationMs.coerceAtLeast(0L)
    if (safeDuration == 0L) {
        return StudioTrimPlan(
            videoDurationMs = 0L,
            startMs = 0L,
            clipDurationMs = 0L,
            keyframeMs = 0L,
            durationGrade = MotionDurationGrade.TOO_SHORT,
        )
    }

    val maxClip = minOf(safeDuration, StudioTrimDefaults.MAX_CLIP_MS)
    val minClip = minOf(safeDuration, StudioTrimDefaults.MIN_CLIP_MS)
    val clampedClip = clipDurationMs.coerceIn(minClip, maxClip)

    val maxStart = (safeDuration - clampedClip).coerceAtLeast(0L)
    val clampedStart = startMs.coerceIn(0L, maxStart)
    val endMs = clampedStart + clampedClip
    val clampedKeyframe = keyframeMs.coerceIn(clampedStart, endMs)

    return StudioTrimPlan(
        videoDurationMs = safeDuration,
        startMs = clampedStart,
        clipDurationMs = clampedClip,
        keyframeMs = clampedKeyframe,
        durationGrade = classifyMotionDuration(clampedClip),
    )
}

/**
 * Builds the recommended optimal Motion Photo window: 2.5 s duration (or full video when shorter)
 * with cover keyframe at 75% into the clip.
 */
fun recommendedTrimWindow(durationMs: Long, startMs: Long = 0L): StudioTrimPlan {
    val safeDuration = durationMs.coerceAtLeast(0L)
    if (safeDuration == 0L) {
        return clampTrimWindow(0L, 0L, 0L, 0L)
    }
    val targetClip = minOf(safeDuration, StudioTrimDefaults.RECOMMENDED_CLIP_MS)
    val maxStart = (safeDuration - targetClip).coerceAtLeast(0L)
    val clampedStart = startMs.coerceIn(0L, maxStart)
    val keyframe = clampedStart + (targetClip * StudioTrimDefaults.RECOMMENDED_KEYFRAME_RATIO).roundToLong()
    return clampTrimWindow(
        durationMs = safeDuration,
        startMs = clampedStart,
        clipDurationMs = targetClip,
        keyframeMs = keyframe,
    )
}

/** Pictures before the main frame, counted at 30 a second when the frame rate is not known. */
fun leadInFrames(video: StudioVideoInfo, plan: StudioTrimPlan): Double =
    plan.keyframeOffsetSec * if (video.fps > 0) video.fps else 30.0

/** What a finished moving photo holds, and how it would do on the iPhone Lock Screen. */
data class PhotoCheck(
    val video: StudioVideoInfo,
    val plan: StudioTrimPlan,
    val motion: FrameMotion?,
    val report: StudioReadinessReport,
)

/** Judges a finished moving photo. The whole video is the clip. A photo that does not say where its main frame is uses the middle. */
fun checkFinishedPhoto(video: StudioVideoInfo, coverUs: Long, motion: FrameMotion?): PhotoCheck {
    val length = video.durationMs
    val main = if (coverUs < 0) length / 2 else (coverUs / 1000).coerceIn(0L, length)
    val plan = StudioTrimPlan(length, 0L, length, main, classifyMotionDuration(length))
    val report = evaluateStudioReadiness(video, plan)
    return PhotoCheck(video, plan, motion, if (motion == null) report else report.adding(motion, repaired = false))
}

/** The clip after "Fix for iPhone": only the values that miss the rules change. */
fun fixedTrimWindow(video: StudioVideoInfo, plan: StudioTrimPlan): StudioTrimPlan {
    val length = if (plan.isGoldenRange) plan.clipDurationMs else minOf(StudioTrimDefaults.RECOMMENDED_CLIP_MS, video.durationMs)
    val start = plan.startMs.coerceAtMost((video.durationMs - length).coerceAtLeast(0L))
    val moved = clampTrimWindow(video.durationMs, start, length, plan.keyframeMs)
    if (leadInFrames(video, moved) >= 13.5) return moved
    val main = start + (length * StudioTrimDefaults.RECOMMENDED_KEYFRAME_RATIO).roundToLong()
    return clampTrimWindow(video.durationMs, start, length, main)
}

/**
 * Evaluates both Android Gallery (Samsung SEFT + Google XMP) readiness and cross-platform
 * iPhone Lock Screen transfer readiness (1.5–3.0s duration, >=0.45s cover lead-in, size).
 */
fun evaluateStudioReadiness(
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
): StudioReadinessReport {
    var score = 100
    val checks = mutableListOf<StudioReadinessCheck>()

    // 1. Duration check
    val durationStatus = when (plan.durationGrade) {
        MotionDurationGrade.GOLDEN -> StudioCheckStatus.PASS
        MotionDurationGrade.SHORT -> {
            score = (score - 15).coerceAtLeast(0)
            StudioCheckStatus.WARN
        }
        MotionDurationGrade.TOO_SHORT -> {
            score = (score - 40).coerceAtLeast(0)
            StudioCheckStatus.FAIL
        }
    }
    checks.add(StudioReadinessCheck(StudioCheckId.DURATION, durationStatus))

    // 2. Frame rate, when the file says it
    val rateStatus = when {
        video.fps <= 0.0 -> null
        video.fps < LockScreen.MIN_FPS -> {
            score = (score - 25).coerceAtLeast(0)
            StudioCheckStatus.WARN
        }
        video.fps > LockScreen.MAX_FPS + 0.5 -> {
            score = (score - 10).coerceAtLeast(0)
            StudioCheckStatus.WARN
        }
        else -> StudioCheckStatus.PASS
    }
    rateStatus?.let { checks.add(StudioReadinessCheck(StudioCheckId.FRAME_RATE, it)) }

    // 3. The trim controls keep the main frame inside the clip
    checks.add(StudioReadinessCheck(StudioCheckId.MAIN_FRAME, StudioCheckStatus.PASS))

    // 4. Frames before the main frame, which the iPhone Lock Screen needs to settle
    val leadIn = leadInFrames(video, plan)
    val leadinStatus = when {
        leadIn >= 13.5 -> StudioCheckStatus.PASS
        leadIn >= 8.0 -> {
            score = (score - 15).coerceAtLeast(0)
            StudioCheckStatus.WARN
        }
        else -> {
            score = (score - 40).coerceAtLeast(0)
            StudioCheckStatus.FAIL
        }
    }
    checks.add(StudioReadinessCheck(StudioCheckId.COVER_LEADIN, leadinStatus))

    // 5. Cross-platform iPhone Lock Screen resolution cap: 1920 for pictures narrower than 3:4, otherwise 2208
    val withinIphoneCap = LockScreen.smallerSize(video.displayWidth, video.displayHeight) == null
    val resStatus = if (withinIphoneCap) {
        StudioCheckStatus.PASS
    } else {
        score = (score - 15).coerceAtLeast(0)
        StudioCheckStatus.WARN
    }
    checks.add(StudioReadinessCheck(StudioCheckId.IPHONE_RESOLUTION, resStatus))

    // 6. Data rate. Like the size it stops only the iPhone, so it warns
    val isTooHeavy = LockScreen.isTooHeavy(video)
    if (isTooHeavy) score = (score - 15).coerceAtLeast(0)
    checks.add(StudioReadinessCheck(StudioCheckId.DATA_RATE, if (isTooHeavy) StudioCheckStatus.WARN else StudioCheckStatus.PASS))

    val androidPass = plan.clipDurationMs >= StudioTrimDefaults.MIN_CLIP_MS
    val iphonePass = durationStatus == StudioCheckStatus.PASS &&
        leadinStatus == StudioCheckStatus.PASS &&
        rateStatus != StudioCheckStatus.WARN &&
        withinIphoneCap &&
        !isTooHeavy

    val hasFail = checks.any { it.status == StudioCheckStatus.FAIL }
    val verdict = when {
        !androidPass || hasFail -> MotionPassVerdict.FAIL
        !iphonePass || score < 85 -> MotionPassVerdict.CAUTION
        else -> MotionPassVerdict.PASS
    }

    return StudioReadinessReport(
        verdict = verdict,
        score = score,
        androidGalleryPass = androidPass,
        iphoneLockScreenPass = iphonePass,
        checks = checks,
    )
}

/**
 * Formats milliseconds into compact decimal seconds (e.g., `2.50s`).
 */
fun formatSecondsMs(ms: Long): String {
    val safe = ms.coerceAtLeast(0L)
    return String.format(Locale.US, "%.2fs", safe / 1000.0)
}
