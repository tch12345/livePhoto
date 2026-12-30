package com.livephotostudio.bridge.domain

import com.livephotostudio.core.FixedClip
import com.livephotostudio.core.FrameMotion
import com.livephotostudio.core.RuleCheck
import com.livephotostudio.core.RuleReport
import com.livephotostudio.core.Verdict
import com.livephotostudio.core.evaluateClip
import com.livephotostudio.core.evaluateFinished
import com.livephotostudio.core.fixForLockScreen
import com.livephotostudio.core.timedClip
import java.util.Locale
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/**
 * Domain models and trim arithmetic of the on-device Motion Photo Studio. No Android framework imports, so everything is
 * verified by fast JVM unit tests. Whether the iPhone Lock Screen moves a clip is decided by the Rust core.
 */
object StudioTrimDefaults {
    const val MIN_CLIP_MS: Long = 500L
    val GOLDEN_MIN_MS: Long = (LockScreen.LIMITS.idealMinSec * 1000).roundToLong()
    const val RECOMMENDED_CLIP_MS: Long = 2500L
    val GOLDEN_MAX_MS: Long = (LockScreen.LIMITS.idealMaxSec * 1000).roundToLong()
    /** The longest clip without Lock Fit, the same as on the iPhone. */
    val MAX_CLIP_MS: Long = (ClipEdit.LIMITS.maxClipSec * 1000).roundToLong()
    const val RECOMMENDED_KEYFRAME_RATIO: Double = 0.75
}

/**
 * The answer of the Rust core for a clip, with the numbers its texts mention: the video as it is written, and the length and
 * main frame of the finished clip.
 */
data class StudioReadiness(
    private val report: RuleReport,
    val written: StudioVideoInfo,
    val lengthSec: Double,
    val coverSec: Double,
) {
    val verdict: Verdict get() = report.verdict
    val score: Int get() = report.score
    val checks: List<RuleCheck> get() = report.checks

    /** Pictures before the main frame, counted at 30 a second when the frame rate is not known. */
    val leadInFrames: Int get() = (coverSec * if (written.fps > 0) written.fps else 30.0).roundToInt()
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
) {
    val endMs: Long get() = startMs + clipDurationMs

    val keyframeOffsetMs: Long get() = (keyframeMs - startMs).coerceIn(0L, clipDurationMs)

    val keyframeOffsetSec: Double get() = keyframeOffsetMs / 1000.0

    val isGoldenRange: Boolean get() = clipDurationMs in StudioTrimDefaults.GOLDEN_MIN_MS..StudioTrimDefaults.GOLDEN_MAX_MS
}

data class StudioCreatedResult(
    val historyId: String,
    val filename: String,
    val contentUri: String,
    val localCopyPath: String,
    val relativePath: String,
    val fileSizeBytes: Long,
    val videoPayloadBytes: Long,
    val durationMs: Long,
    val width: Int,
    val height: Int,
    val keyframeOffsetMs: Long,
    val readinessScore: Int = 100,
    val passVerdict: Verdict = Verdict.PASS,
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
    val passVerdict: Verdict = Verdict.PASS,
)

/**
 * Pure math helper clamping start, duration (from 500 ms to [longestMs], when the video allows), and cover keyframe
 * inside `[startMs, endMs]`.
 */
fun clampTrimWindow(
    durationMs: Long,
    startMs: Long,
    clipDurationMs: Long,
    keyframeMs: Long,
    longestMs: Long = StudioTrimDefaults.MAX_CLIP_MS,
): StudioTrimPlan {
    val safeDuration = durationMs.coerceAtLeast(0L)
    if (safeDuration == 0L) {
        return StudioTrimPlan(
            videoDurationMs = 0L,
            startMs = 0L,
            clipDurationMs = 0L,
            keyframeMs = 0L,
        )
    }

    val maxClip = minOf(safeDuration, longestMs)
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

/** What a finished moving photo holds, and how it would do on the iPhone Lock Screen. */
data class PhotoCheck(
    val video: StudioVideoInfo,
    val plan: StudioTrimPlan,
    val motion: FrameMotion?,
    val report: StudioReadiness,
)

/** Judges a finished moving photo. The whole video is the clip. A photo that does not say where its main frame is uses the middle. */
fun checkFinishedPhoto(video: StudioVideoInfo, coverUs: Long, motion: FrameMotion?): PhotoCheck {
    val length = video.durationMs
    val main = if (coverUs < 0) length / 2 else (coverUs / 1000).coerceIn(0L, length)
    return PhotoCheck(video, StudioTrimPlan(length, 0L, length, main), motion, evaluateFinishedVideo(video, main / 1000.0, motion, isRepaired = false))
}

/** Judges a video that was written. [isRepaired] when its repeated frames were left out. */
fun evaluateFinishedVideo(video: StudioVideoInfo, coverSec: Double, motion: FrameMotion?, isRepaired: Boolean) = StudioReadiness(
    evaluateFinished(video.facts(), coverSec, motion, isRepaired, forAndroid = true), video, video.durationMs / 1000.0, coverSec,
)

/** Judges a clip as it will be written. [motion] is added once it was measured. */
fun evaluateStudioReadiness(
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    edit: ClipEdit = ClipEdit(),
    keepOriginal: Boolean = false,
    motion: FrameMotion? = null,
): StudioReadiness {
    val clip = timedClip(edit.timing(plan.clipDurationMs / 1000.0, plan.keyframeOffsetSec))
    val report = evaluateClip(
        edit.turned(video).facts(), plan.startMs / 1000.0, plan.clipDurationMs / 1000.0, plan.keyframeMs / 1000.0,
        edit.choices(keepOriginal), motion,
    )
    return StudioReadiness(report, writtenVideo(video, plan.clipDurationMs, edit, keepOriginal), clip.duration, clip.cover)
}

/** What "Fix for iPhone" changes: only the values that miss the rules. */
fun lockScreenFix(video: StudioVideoInfo, plan: StudioTrimPlan, edit: ClipEdit, keepOriginal: Boolean): FixedClip = fixForLockScreen(
    edit.turned(video).facts(), plan.startMs / 1000.0, plan.clipDurationMs / 1000.0, plan.keyframeMs / 1000.0, edit.choices(keepOriginal),
)

/** The clip after a [lockScreenFix]. */
fun fixedTrimWindow(video: StudioVideoInfo, fix: FixedClip, edit: ClipEdit): StudioTrimPlan {
    fun ms(seconds: Double) = (seconds * 1000).roundToLong()
    return clampTrimWindow(video.durationMs, ms(fix.startSec), ms(fix.durationSec), ms(fix.keyframeSec), edit.longestClipMs)
}

/**
 * Formats milliseconds into compact decimal seconds (e.g., `2.50s`).
 */
fun formatSecondsMs(ms: Long): String {
    val safe = ms.coerceAtLeast(0L)
    return String.format(Locale.US, "%.2fs", safe / 1000.0)
}
