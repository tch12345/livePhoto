package com.livephotostudio.bridge.media

import android.content.Context
import android.net.Uri
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.OutputFrames
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.planOutputFrames
import kotlin.math.abs
import kotlin.math.max

/**
 * Which frames of the main video a clip shows, and when. The renderer and the preview both use it, so they agree on
 * the main frame. Reads the file, so not for the main thread.
 *
 * @param repeated times of the frames to leave out, in seconds from the start of the clip
 */
internal class ClipFrames(
    context: Context,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    edit: ClipEdit,
    repeated: List<Double>,
    meets: Boolean = false,
) {
    /** The stored times (µs) of the used frames, in the order of the file. */
    val usedUs: List<Long>
    val output: OutputFrames

    init {
        val startUs = plan.startMs * 1000
        val stored = frameTimesUs(context, Uri.parse(video.uriString), startUs, startUs + plan.clipDurationMs * 1000)
            .associateBy { max(0L, it - startUs) / 1e6 }
        output = planOutputFrames(
            stored.keys.toList(), plan.clipDurationMs / 1000.0, plan.keyframeOffsetSec, edit.changesSpeed, video.fps,
            repeated, meets, edit.direction, edit.wakeFit, edit.wakeTargetSec,
        )
        usedUs = stored.filterKeys { time -> repeated.none { abs(it - time) < 0.001 } }.values.toList()
    }

    /** The stored time of the frame that the finished video shows at the main frame. */
    val coverUs: Long get() = usedUs[output.order[output.coverPlace]]
}
