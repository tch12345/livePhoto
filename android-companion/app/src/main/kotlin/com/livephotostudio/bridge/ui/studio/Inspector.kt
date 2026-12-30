package com.livephotostudio.bridge.ui.studio

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Dangerous
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.PixelSize
import com.livephotostudio.bridge.domain.StudioCreatedResult
import com.livephotostudio.bridge.domain.StudioReadiness
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.domain.adaptation
import com.livephotostudio.bridge.domain.formatSecondsMs
import com.livephotostudio.bridge.domain.lockScreenFix
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.batch.batchSummary
import com.livephotostudio.bridge.ui.components.ActionButton
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.AppSwitch
import com.livephotostudio.bridge.ui.components.FoldOut
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.NoticeRow
import com.livephotostudio.bridge.ui.components.RowOrStack
import com.livephotostudio.bridge.ui.components.ValueRow
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import com.livephotostudio.core.CheckStatus
import com.livephotostudio.core.FixedClip
import com.livephotostudio.core.FrameMotion
import com.livephotostudio.core.RuleCheck
import com.livephotostudio.core.Verdict
import java.util.Locale
import kotlin.math.roundToLong

internal fun verdictText(verdict: Verdict): Int = when (verdict) {
    Verdict.PASS -> R.string.verdict_pass
    Verdict.RISK -> R.string.verdict_risk
    Verdict.FAIL -> R.string.verdict_fail
}

internal fun verdictIcon(verdict: Verdict): ImageVector = when (verdict) {
    Verdict.PASS -> Icons.Rounded.CheckCircle
    Verdict.RISK -> Icons.Rounded.Warning
    Verdict.FAIL -> Icons.Rounded.Dangerous
}

@Composable
internal fun verdictColor(verdict: Verdict): Color = when (verdict) {
    Verdict.PASS -> App.colors.green
    Verdict.RISK -> App.colors.orange
    Verdict.FAIL -> App.colors.red
}

private fun ms(seconds: Double) = (seconds * 1000).roundToLong()

/** Whether the fix would do anything. An encoded clip gets its size and frame rate anyway. */
private fun FixedClip.changes(plan: StudioTrimPlan, keepsOriginal: Boolean): Boolean =
    ms(durationSec) != plan.clipDurationMs || ms(keyframeSec) != plan.keyframeMs ||
        keepsOriginal && adaptation.let { it.size != null || it.fps != null || it.lighter }

/** Problems first, then what passed, folded away. The verdict itself is shown once, in [CreateBar]. */
@Composable
internal fun ChecksCard(
    report: StudioReadiness,
    source: StudioVideoInfo,
    plan: StudioTrimPlan,
    motion: FrameMotion?,
    /** null for a finished photo, which cannot be changed here. */
    fix: FixedClip?,
    keepsOriginal: Boolean,
    enabled: Boolean,
    onFix: (() -> Unit)?,
) {
    val colors = App.colors
    val (passed, problems) = report.checks.filter { it.id in WORDED_CHECKS }.partition { it.status == CheckStatus.PASS }
    var isOpen by rememberSaveable { mutableStateOf(false) }
    AppCard(spacing = 10.dp) {
        for (check in problems) {
            val (title, detail) = checkText(check, report, source, motion)
            val isFail = check.status == CheckStatus.FAIL
            NoticeRow(
                if (isFail) Icons.Rounded.Dangerous else Icons.Rounded.Warning,
                if (isFail) colors.red else colors.orange, title, detail,
            )
        }

        // An encoded clip gets its size and frame rate anyway.
        val needed = fix?.adaptation?.takeIf { keepsOriginal }
        val (smaller, rate) = needed?.size?.let(::PixelSize) to needed?.fps
        val isEncodedThen = smaller != null || rate != null || needed?.lighter == true
        if (onFix != null && fix != null && problems.isNotEmpty() && fix.changes(plan, keepsOriginal)) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (ms(fix.durationSec) != plan.clipDurationMs) {
                    ValueRow(
                        stringResource(R.string.check_length),
                        "${formatSecondsMs(plan.clipDurationMs)} → ${formatSecondsMs(ms(fix.durationSec))}",
                    )
                }
                if (ms(fix.keyframeSec) != plan.keyframeMs) {
                    ValueRow(
                        stringResource(R.string.check_main),
                        "${formatSecondsMs(plan.keyframeMs)} → ${formatSecondsMs(ms(fix.keyframeSec))}",
                    )
                }
                if (smaller != null) {
                    ValueRow(stringResource(R.string.check_size), "${source.displayWidth}×${source.displayHeight} → $smaller")
                }
                if (rate != null) {
                    ValueRow(stringResource(R.string.check_rate), String.format(Locale.US, "%.1f fps → %.0f fps", source.fps, rate))
                }
                if (isEncodedThen) {
                    ValueRow(
                        stringResource(R.string.fix_video),
                        "${stringResource(R.string.preview_original)} → ${stringResource(R.string.result_encoded)}",
                    )
                }
            }
            ActionButton(
                stringResource(R.string.fix_button), onFix, Modifier.fillMaxWidth(),
                enabled = enabled,
            )
        }

        FoldOut(stringResource(R.string.checks_passed, passed.size), isOpen, { isOpen = !isOpen }) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (check in passed) {
                    val (title, detail) = checkText(check, report, source, motion)
                    ValueRow(title, detail)
                }
            }
        }
    }
}

/** The checks this app has words for. The names are those of `crates/livephoto-core/src/wallpaper.rs`. */
private val WORDED_CHECKS = setOf("duration", "fps", "keyframe", "leadin", "size", "bitrate", "condense", "motion")

@Composable
private fun checkText(check: RuleCheck, report: StudioReadiness, source: StudioVideoInfo, motion: FrameMotion?): Pair<String, String> {
    val isPass = check.status == CheckStatus.PASS
    val isWarn = check.status == CheckStatus.WARN
    val video = report.written
    return when (check.id) {
        "duration" -> stringResource(R.string.check_length) to stringResource(
            if (isPass) R.string.check_length_value else if (isWarn) R.string.check_length_warn else R.string.check_length_fail,
            report.lengthSec,
        )
        "fps" -> when {
            isPass -> stringResource(
                if (source.fps > 0 && video.fps != source.fps) R.string.check_rate_adjusted else R.string.check_rate,
            ) to String.format(Locale.US, "%.0f fps", video.fps)
            video.fps > 60 -> stringResource(R.string.check_rate_high) to stringResource(R.string.check_rate_high_detail, video.fps)
            else -> stringResource(R.string.check_rate_low) to stringResource(R.string.check_rate_low_detail, video.fps)
        }
        "keyframe" -> stringResource(R.string.check_main) to stringResource(R.string.check_main_value, report.coverSec)
        "leadin" -> {
            val frames = report.leadInFrames
            when {
                isPass -> stringResource(R.string.check_before) to (if (video.fps > 0) "$frames" else "≈ $frames")
                isWarn -> stringResource(R.string.check_before_warn) to stringResource(R.string.check_before_warn_detail, frames)
                else -> stringResource(R.string.check_before_fail) to stringResource(R.string.check_before_fail_detail, frames)
            }
        }
        "size" -> {
            val size = "${video.displayWidth}×${video.displayHeight}"
            when {
                !isPass -> stringResource(R.string.check_size_warn) to stringResource(R.string.check_size_warn_detail, size)
                source.adaptation().size?.let(::PixelSize) == PixelSize(video.displayWidth, video.displayHeight) ->
                    stringResource(R.string.check_size) to
                        stringResource(R.string.check_size_smaller, size, "${source.displayWidth}×${source.displayHeight}")
                else -> stringResource(R.string.check_size) to size
            }
        }
        "bitrate" ->
            if (isPass) {
                stringResource(R.string.check_data) to stringResource(R.string.check_data_value)
            } else {
                stringResource(R.string.check_data_warn) to stringResource(R.string.check_data_warn_detail)
            }
        "condense" -> stringResource(R.string.check_condense) to stringResource(
            when {
                isPass -> R.string.check_condense_pass
                isWarn -> R.string.check_condense_warn
                else -> R.string.check_condense_fail
            },
        )
        else -> stringResource(R.string.check_motion) to when {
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
    Text(videoFacts(video), style = MaterialTheme.typography.bodySmall.digits(), color = App.colors.secondary)
    SwitchRow(R.string.keep_title, R.string.keep_help, state.studioKeepOriginal, enabled) {
        onEvent(BridgeUiEvent.StudioKeepOriginalChanged(it))
    }
    Text(
        stringResource(if (state.willEncode) R.string.keep_encoded else R.string.keep_copied),
        style = MaterialTheme.typography.bodySmall,
        color = App.colors.secondary,
    )
    if (state.isTooSmall) Text(stringResource(R.string.keep_small), style = MaterialTheme.typography.bodySmall, color = App.colors.orange)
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
            style = MaterialTheme.typography.bodySmall,
            color = App.colors.secondary,
        )
    }
}

@Composable
internal fun SwitchRow(titleRes: Int, helpRes: Int, checked: Boolean, enabled: Boolean, onChange: (Boolean) -> Unit) {
    val title = stringResource(titleRes)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
            Text(title, style = MaterialTheme.typography.bodyMedium.weight(FontWeight.Medium), modifier = Modifier.weight(1f, fill = false))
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
    val isReady = result.passVerdict != Verdict.FAIL
    var isOpen by rememberSaveable(result.historyId) { mutableStateOf(false) }
    AppCard(modifier, spacing = 10.dp) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(
                if (isReady) Icons.Rounded.CheckCircle else Icons.Rounded.Warning, null,
                tint = if (isReady) colors.green else colors.orange, modifier = Modifier.size(22.dp),
            )
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(stringResource(R.string.result_title), style = MaterialTheme.typography.titleMedium)
                if (!isReady) Text(stringResource(R.string.result_not_ready), style = MaterialTheme.typography.bodyMedium)
                val mode = stringResource(if (result.encoded) R.string.result_encoded else R.string.result_original)
                Text(
                    "${result.width}×${result.height} · ${formatSecondsMs(result.durationMs)} · $mode",
                    style = MaterialTheme.typography.bodySmall.digits(),
                    color = colors.secondary,
                )
            }
        }
        RowOrStack(spacing = 10.dp) {
            ActionButton(stringResource(R.string.open_gallery), onOpenGallery, icon = Icons.Rounded.PhotoLibrary)
            ActionButton(stringResource(R.string.result_send_iphone), onSendToIphone, icon = Icons.Rounded.QrCode)
        }
        // Read back from the finished file.
        FoldOut(stringResource(R.string.result_details), isOpen, { isOpen = !isOpen }) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                ValueRow(stringResource(R.string.result_file), result.filename)
                ValueRow(stringResource(R.string.result_folder), result.relativePath)
                ValueRow(stringResource(R.string.result_total), TransferProtocol.formatByteSize(result.fileSizeBytes))
                ValueRow(stringResource(R.string.result_video), TransferProtocol.formatByteSize(result.videoPayloadBytes))
                ValueRow(stringResource(R.string.check_main), "+${formatSecondsMs(result.keyframeOffsetMs)}")
            }
        }
    }
}

/** The verdict and the Create button. It stays at the lower edge, so both are always in view. */
@Composable
internal fun CreateBar(
    state: BridgeUiState,
    onOpenBatch: () -> Unit,
    /** Opens the checks and options, null when they are on the page already. */
    onDetails: (() -> Unit)?,
    onFix: () -> Unit,
    onCreate: () -> Unit,
) = Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
    Box(
        Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom)),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            Modifier.widthIn(max = 680.dp).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (state.isCreating) {
                Box(Modifier.height(48.dp), contentAlignment = Alignment.CenterStart) {
                    Text(state.creationStatus, style = MaterialTheme.typography.bodyMedium)
                }
                Box(Modifier.height(52.dp), contentAlignment = Alignment.Center) {
                    LinearProgressIndicator({ state.creationProgress.coerceIn(0f, 1f) }, Modifier.fillMaxWidth())
                }
                return@Column
            }
            state.studioReadiness?.let { VerdictLine(state, it, onDetails, onFix) }
            if (state.isBatchRunning) {
                // The encoder is busy, so this video has to wait.
                ActionButton(batchSummary(state), onOpenBatch, Modifier.fillMaxWidth())
            } else {
                ActionButton(
                    stringResource(R.string.create_button), onCreate, Modifier.fillMaxWidth(), isMain = true,
                    enabled = state.studioVideo != null && !state.isProbing && !state.isBatchSaving,
                )
            }
        }
    }
}

/** One line of the same height in every state, so nothing moves while a finger changes the clip. */
@Composable
private fun VerdictLine(state: BridgeUiState, report: StudioReadiness, onDetails: (() -> Unit)?, onFix: () -> Unit) {
    val video = state.studioVideo ?: return
    val plan = state.studioPlan ?: return
    val worded = report.checks.filter { it.id in WORDED_CHECKS }
    val problem = worded.firstOrNull { it.status == CheckStatus.FAIL } ?: worded.firstOrNull { it.status == CheckStatus.WARN }
    val error = state.studioError.takeIf { onDetails != null }
    val color = if (error != null) App.colors.red else verdictColor(report.verdict)
    // The problem itself says more than "with a warning". Beside the open checks it would say it twice.
    val text = error
        ?: problem?.takeIf { onDetails != null }?.let { checkText(it, report, video, state.studioMotion).first }
        ?: stringResource(verdictText(report.verdict))
    val score = stringResource(R.string.verdict_score_a11y, report.score)
    val line = @Composable {
        Row(
            Modifier.fillMaxSize().padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(if (error != null) Icons.Rounded.Warning else verdictIcon(report.verdict), null, tint = color)
            Text(
                text, style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f),
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            if (error == null) {
                Text(
                    "${report.score}/100", style = MaterialTheme.typography.bodySmall.digits(), color = App.colors.secondary,
                    modifier = Modifier.clearAndSetSemantics { contentDescription = score },
                )
            }
            if (onDetails != null) Icon(Icons.Rounded.ExpandLess, null, tint = App.colors.secondary)
        }
    }
    Row(Modifier.height(48.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val ground = color.copy(alpha = 0.14f)
        val place = Modifier.weight(1f).height(44.dp)
        if (onDetails != null) {
            Surface(onDetails, place, shape = MaterialTheme.shapes.extraLarge, color = ground, content = line)
            val hasFix = problem != null &&
                lockScreenFix(video, plan, state.activeEdit, state.studioKeepOriginal).changes(plan, state.studioKeepOriginal)
            if (hasFix) {
                val label = stringResource(R.string.fix_button)
                ActionButton(stringResource(R.string.fix_short), onFix, Modifier.semantics { contentDescription = label })
            }
        } else {
            Surface(place, shape = MaterialTheme.shapes.extraLarge, color = ground, content = line)
        }
    }
}
