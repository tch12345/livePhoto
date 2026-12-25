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

data class StudioVideoInfo(
    val uriString: String,
    val displayName: String,
    val durationMs: Long,
    val width: Int,
    val height: Int,
    val rotationDegrees: Int,
    val fileSizeBytes: Long,
) {
    val normalizedRotation: Int
        get() = ((rotationDegrees % 360) + 360) % 360

    val displayWidth: Int
        get() = if (normalizedRotation == 90 || normalizedRotation == 270) height else width

    val displayHeight: Int
        get() = if (normalizedRotation == 90 || normalizedRotation == 270) width else height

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

/**
 * Formats milliseconds into compact decimal seconds (e.g., `2.50s`).
 */
fun formatSecondsMs(ms: Long): String {
    val safe = ms.coerceAtLeast(0L)
    return String.format(Locale.US, "%.2fs", safe / 1000.0)
}
