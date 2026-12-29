package com.livephotostudio.bridge.ui.studio

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Dangerous
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.FrameMotion
import com.livephotostudio.bridge.domain.LockScreen
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.domain.PixelSize
import com.livephotostudio.bridge.domain.StudioCheckId
import com.livephotostudio.bridge.domain.StudioCheckStatus
import com.livephotostudio.bridge.domain.StudioCreatedResult
import com.livephotostudio.bridge.domain.StudioReadinessCheck
import com.livephotostudio.bridge.domain.StudioReadinessReport
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.domain.fixedTrimWindow
import com.livephotostudio.bridge.domain.formatSecondsMs
import com.livephotostudio.bridge.domain.leadInFrames
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.batch.batchSummary
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.AppSwitch
import com.livephotostudio.bridge.ui.components.FoldOut
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.NoticeRow
import com.livephotostudio.bridge.ui.components.PillButton
import com.livephotostudio.bridge.ui.components.PillStyle
import com.livephotostudio.bridge.ui.components.RowOrStack
import com.livephotostudio.bridge.ui.components.ValueRow
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import java.util.Locale
import kotlin.math.floor

internal fun verdictText(verdict: MotionPassVerdict): Int = when (verdict) {
    MotionPassVerdict.PASS -> R.string.verdict_pass
    MotionPassVerdict.CAUTION -> R.string.verdict_risk
    MotionPassVerdict.FAIL -> R.string.verdict_fail
}

internal fun verdictIcon(verdict: MotionPassVerdict): ImageVector = when (verdict) {
    MotionPassVerdict.PASS -> Icons.Rounded.CheckCircle
    MotionPassVerdict.CAUTION -> Icons.Rounded.Warning
    MotionPassVerdict.FAIL -> Icons.Rounded.Dangerous
}

@Composable
internal fun verdictColor(verdict: MotionPassVerdict): Color = when (verdict) {
    MotionPassVerdict.PASS -> App.colors.green
    MotionPassVerdict.CAUTION -> App.colors.orange
    MotionPassVerdict.FAIL -> App.colors.red
}

/** Problems first, then what passed, folded away. The verdict itself is shown once, in [CreateBar]. */
@Composable
internal fun ChecksCard(
    report: StudioReadinessReport,
    source: StudioVideoInfo,
    /** The video as it will be in the photo. */
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    motion: FrameMotion?,
    keepsOriginal: Boolean,
    enabled: Boolean,
    /** null for a finished photo, which cannot be changed here. */
    onFix: (() -> Unit)?,
) {
    val colors = App.colors
    val (passed, problems) = report.checks.partition { it.status == StudioCheckStatus.PASS }
    var isOpen by rememberSaveable { mutableStateOf(false) }
    AppCard(spacing = 10.dp) {
        for (check in problems) {
            val (title, detail) = checkText(check, source, video, plan, motion)
            val isFail = check.status == StudioCheckStatus.FAIL
            NoticeRow(
                if (isFail) Icons.Rounded.Dangerous else Icons.Rounded.Warning,
                if (isFail) colors.red else colors.orange, title, detail,
            )
        }

        val fixed = fixedTrimWindow(video, plan)
        val smaller = LockScreen.smallerSize(source.displayWidth, source.displayHeight).takeIf { keepsOriginal }
        val rate = LockScreen.adjustedFps(source.fps).takeIf { keepsOriginal }
        val isHeavy = keepsOriginal && LockScreen.isTooHeavy(source)
        if (onFix != null && problems.isNotEmpty() && (fixed != plan || smaller != null || rate != null || isHeavy)) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (fixed.clipDurationMs != plan.clipDurationMs) {
                    ValueRow(
                        stringResource(R.string.check_length),
                        "${formatSecondsMs(plan.clipDurationMs)} → ${formatSecondsMs(fixed.clipDurationMs)}",
                    )
                }
                if (fixed.keyframeMs != plan.keyframeMs) {
                    ValueRow(
                        stringResource(R.string.check_main),
                        "${formatSecondsMs(plan.keyframeMs)} → ${formatSecondsMs(fixed.keyframeMs)}",
                    )
                }
                if (smaller != null) {
                    ValueRow(stringResource(R.string.check_size), "${source.displayWidth}×${source.displayHeight} → $smaller")
                }
                if (rate != null) {
                    ValueRow(stringResource(R.string.check_rate), String.format(Locale.US, "%.1f fps → %.0f fps", source.fps, rate))
                }
                if (smaller != null || rate != null || isHeavy) {
                    ValueRow(
                        stringResource(R.string.fix_video),
                        "${stringResource(R.string.preview_original)} → ${stringResource(R.string.result_encoded)}",
                    )
                }
            }
            PillButton(
                stringResource(R.string.fix_button), onFix, Modifier.fillMaxWidth(),
                enabled = enabled, textStyle = Type.subheadline.weight(FontWeight.SemiBold),
            )
        }

        FoldOut(stringResource(R.string.checks_passed, passed.size), isOpen, { isOpen = !isOpen }) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (check in passed) {
                    val (title, detail) = checkText(check, source, video, plan, motion)
                    ValueRow(title, detail)
                }
            }
        }
    }
}

@Composable
private fun checkText(
    check: StudioReadinessCheck,
    source: StudioVideoInfo,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    motion: FrameMotion?,
): Pair<String, String> {
    val isPass = check.status == StudioCheckStatus.PASS
    val isWarn = check.status == StudioCheckStatus.WARN
    return when (check.id) {
        StudioCheckId.DURATION -> stringResource(R.string.check_length) to stringResource(
            if (isPass) R.string.check_length_value else if (isWarn) R.string.check_length_warn else R.string.check_length_fail,
            plan.clipDurationMs / 1000.0,
        )
        StudioCheckId.FRAME_RATE -> when {
            isPass -> stringResource(
                if (LockScreen.adjustedFps(source.fps) != null) R.string.check_rate_adjusted else R.string.check_rate,
            ) to String.format(Locale.US, "%.0f fps", video.fps)
            video.fps > 60 -> stringResource(R.string.check_rate_high) to stringResource(R.string.check_rate_high_detail, video.fps)
            else -> stringResource(R.string.check_rate_low) to stringResource(R.string.check_rate_low_detail, video.fps)
        }
        StudioCheckId.MAIN_FRAME ->
            stringResource(R.string.check_main) to stringResource(R.string.check_main_value, plan.keyframeOffsetSec)
        StudioCheckId.COVER_LEADIN -> {
            val frames = floor(leadInFrames(video, plan) + 0.5).toInt()
            when {
                isPass -> stringResource(R.string.check_before) to (if (video.fps > 0) "$frames" else "≈ $frames")
                isWarn -> stringResource(R.string.check_before_warn) to stringResource(R.string.check_before_warn_detail, frames)
                else -> stringResource(R.string.check_before_fail) to stringResource(R.string.check_before_fail_detail, frames)
            }
        }
        StudioCheckId.IPHONE_RESOLUTION -> {
            val size = "${video.displayWidth}×${video.displayHeight}"
            when {
                !isPass -> stringResource(R.string.check_size_warn) to stringResource(R.string.check_size_warn_detail, size)
                LockScreen.smallerSize(source.displayWidth, source.displayHeight) == PixelSize(video.displayWidth, video.displayHeight) -> stringResource(R.string.check_size) to
                    stringResource(R.string.check_size_smaller, size, "${source.displayWidth}×${source.displayHeight}")
                else -> stringResource(R.string.check_size) to size
            }
        }
        StudioCheckId.DATA_RATE ->
            if (isPass) {
                stringResource(R.string.check_data) to stringResource(R.string.check_data_value)
            } else {
                stringResource(R.string.check_data_warn) to stringResource(R.string.check_data_warn_detail)
            }
        StudioCheckId.CONDENSE -> stringResource(R.string.check_condense) to stringResource(
            when {
                isPass -> R.string.check_condense_pass
                isWarn -> R.string.check_condense_warn
                else -> R.string.check_condense_fail
            },
        )
        StudioCheckId.MOTION -> stringResource(R.string.check_motion) to when {
            motion == null -> ""
            isPass -> stringResource(R.string.check_motion_value, motion.totalFrames)
            isWarn -> stringResource(R.string.check_motion_warn, motion.frozenFrames, motion.jumps)
            else -> stringResource(R.string.check_motion_fail, motion.frozenFrames, motion.jumps)
        }
    }
}

/** How the photo is written. A switch for something the video does not have is left out. */
@Composable
internal fun OutputCard(state: BridgeUiState, video: StudioVideoInfo, onEvent: (BridgeUiEvent) -> Unit) = AppCard {
    val enabled = !state.isCreating
    SwitchRow(R.string.keep_title, R.string.keep_help, state.studioKeepOriginal, enabled) {
        onEvent(BridgeUiEvent.StudioKeepOriginalChanged(it))
    }
    Text(
        stringResource(if (state.willEncode) R.string.keep_encoded else R.string.keep_copied),
        style = Type.caption,
        color = App.colors.secondary,
    )
    if (state.isTooSmall) Text(stringResource(R.string.keep_small), style = Type.caption, color = App.colors.orange)
    if (video.hasAudio) {
        SwitchRow(R.string.sound_title, R.string.sound_help, state.studioRemoveSound || state.cannotHaveSound, enabled && !state.cannotHaveSound) {
            onEvent(BridgeUiEvent.StudioRemoveSoundChanged(it))
        }
    }
    if (!video.source.isEmpty) {
        SwitchRow(R.string.info_title, R.string.info_help, state.studioKeepInfo, enabled) {
            onEvent(BridgeUiEvent.StudioKeepInfoChanged(it))
        }
        // What was found, because a video often names only one of them.
        Text(
            listOfNotNull(video.source.place?.let { stringResource(R.string.info_place) }, video.source.camera).joinToString(" · "),
            style = Type.caption,
            color = App.colors.secondary,
        )
    }
}

@Composable
internal fun SwitchRow(titleRes: Int, helpRes: Int, checked: Boolean, enabled: Boolean, onChange: (Boolean) -> Unit) {
    val title = stringResource(titleRes)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
            Text(title, style = Type.subheadline.weight(FontWeight.Medium), modifier = Modifier.weight(1f, fill = false))
            HelpTip(helpRes)
        }
        AppSwitch(checked, onChange, title, enabled = enabled)
    }
}

@Composable
internal fun ResultCard(
    result: StudioCreatedResult,
    onOpenGallery: () -> Unit,
    onSendToIphone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = App.colors
    val isReady = result.passVerdict != MotionPassVerdict.FAIL
    var isOpen by rememberSaveable(result.historyId) { mutableStateOf(false) }
    AppCard(modifier, spacing = 10.dp) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(
                if (isReady) Icons.Rounded.CheckCircle else Icons.Rounded.Warning, null,
                tint = if (isReady) colors.green else colors.orange, modifier = Modifier.size(22.dp),
            )
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(stringResource(R.string.result_title), style = Type.headline)
                if (!isReady) Text(stringResource(R.string.result_not_ready), style = Type.subheadline)
                val mode = stringResource(if (result.encoded) R.string.result_encoded else R.string.result_original)
                Text(
                    "${result.width}×${result.height} · ${formatSecondsMs(result.durationMs)} · $mode",
                    style = Type.caption.digits(),
                    color = colors.secondary,
                )
            }
        }
        RowOrStack(spacing = 10.dp) {
            PillButton(stringResource(R.string.open_gallery), onOpenGallery, icon = Icons.Rounded.PhotoLibrary)
            PillButton(stringResource(R.string.result_send_iphone), onSendToIphone, icon = Icons.Rounded.QrCode)
        }
        // Read back from the finished file.
        FoldOut(stringResource(R.string.result_details), isOpen, { isOpen = !isOpen }) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                ValueRow(stringResource(R.string.result_file), result.filename)
                ValueRow(stringResource(R.string.result_folder), result.relativePath)
                ValueRow(stringResource(R.string.result_total), TransferProtocol.formatByteSize(result.fileSizeBytes))
                ValueRow(stringResource(R.string.result_video), TransferProtocol.formatByteSize(result.videoPayloadBytes.toLong()))
                ValueRow(stringResource(R.string.check_main), "+${formatSecondsMs(result.keyframeOffsetMs)}")
            }
        }
    }
}

/** The verdict and the Create button. It stays at the lower edge, so both are always in view. */
@Composable
internal fun CreateBar(state: BridgeUiState, onOpenBatch: () -> Unit, onCreate: () -> Unit) = Box(
    Modifier.fillMaxWidth().background(App.colors.card),
    contentAlignment = Alignment.Center,
) {
    Column(
        Modifier.widthIn(max = 680.dp).fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (state.isCreating) {
            Text(state.creationStatus, style = Type.subheadline)
            Box(Modifier.fillMaxWidth().padding(vertical = 14.dp)) {
                LinearProgressIndicator(
                    progress = { state.creationProgress.coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth(),
                    color = App.colors.accent,
                    trackColor = App.colors.fill,
                    drawStopIndicator = {},
                )
            }
        } else {
            state.studioReadiness?.let { report ->
                val score = stringResource(R.string.verdict_score_a11y, report.score)
                Row(
                    Modifier.semantics(mergeDescendants = true) {},
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(verdictIcon(report.verdict), null, tint = verdictColor(report.verdict), modifier = Modifier.size(20.dp))
                    Text(
                        stringResource(verdictText(report.verdict)),
                        style = Type.subheadline.weight(FontWeight.SemiBold),
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        "${report.score}/100",
                        style = Type.caption.digits(),
                        color = App.colors.secondary,
                        modifier = Modifier.clearAndSetSemantics { contentDescription = score },
                    )
                }
            }
            if (state.isBatchRunning) {
                // The encoder is busy, so this video has to wait.
                PillButton(batchSummary(state), onOpenBatch, Modifier.fillMaxWidth(), height = 50.dp, textStyle = Type.headline)
                return@Column
            }
            PillButton(
                stringResource(R.string.create_button), onCreate, Modifier.fillMaxWidth(),
                style = PillStyle.PRIMARY, height = 50.dp, textStyle = Type.headline, enabled = !state.isProbing && !state.isBatchSaving,
            )
        }
    }
}
