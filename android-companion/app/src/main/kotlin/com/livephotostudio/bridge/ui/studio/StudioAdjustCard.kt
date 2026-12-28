package com.livephotostudio.bridge.ui.studio

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.CollageLayout
import com.livephotostudio.bridge.domain.MotionCurve
import com.livephotostudio.bridge.domain.PanelFraming
import com.livephotostudio.bridge.domain.StudioCanvas
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.fitZoom
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToInt

private val MainFrameGold = Color(0xFFF59E0B)

/** Play and loop, right below the picture. */
@Composable
internal fun StudioPlayRow(state: BridgeUiState, onEvent: (BridgeUiEvent) -> Unit) {
    val active = state.studioPlayback != null || state.isLoadingPlayback
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
        FilledTonalButton(
            onClick = { onEvent(BridgeUiEvent.StudioPlayClicked) },
            enabled = !state.isBusy,
            modifier = Modifier.weight(1f).height(48.dp),
        ) {
            if (state.isLoadingPlayback) {
                CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
            } else {
                Icon(if (active) Icons.Rounded.Stop else Icons.Rounded.PlayArrow, contentDescription = null)
            }
            Spacer(Modifier.width(8.dp))
            Text(stringResource(if (active) R.string.studio_action_stop else R.string.studio_action_play), maxLines = 1)
        }
        FilterChip(
            selected = state.studioLoop,
            onClick = { onEvent(BridgeUiEvent.StudioLoopClicked) },
            enabled = !state.isBusy,
            leadingIcon = { Icon(Icons.Rounded.Repeat, contentDescription = null, Modifier.size(18.dp)) },
            label = { Text(stringResource(R.string.studio_action_loop)) },
            modifier = Modifier.height(48.dp),
        )
    }
}

/** Fit, Motion and Collage: the same adjustments as in the desktop app. */
@Composable
internal fun StudioAdjustCard(
    state: BridgeUiState,
    video: StudioVideoInfo,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    onPickCollageVideo: (Int?) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    var section by rememberSaveable { mutableIntStateOf(0) }
    val enabled = !state.isBusy
    ElevatedCard(shape = RoundedCornerShape(20.dp), modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Choice(
                labels = listOf(R.string.studio_adjust_fit, R.string.studio_adjust_motion, R.string.studio_adjust_collage),
                selected = section,
                enabled = true,
            ) { section = it }
            when (section) {
                0 -> if (state.studioEdit.isCollage) {
                    PanelControls(state, enabled, onEvent)
                } else {
                    FitControls(state.studioEdit, video, enabled, onEvent)
                }
                1 -> MotionControls(state.studioEdit, plan, moment, enabled, onEvent)
                else -> CollageControls(state.studioEdit, video, enabled, onPickCollageVideo, onEvent)
            }
        }
    }
}

@Composable
private fun Choice(labels: List<Int>, selected: Int, enabled: Boolean, onSelect: (Int) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        labels.forEachIndexed { index, label ->
            SegmentedButton(
                selected = index == selected,
                onClick = { onSelect(index) },
                enabled = enabled,
                shape = SegmentedButtonDefaults.itemShape(index, labels.size),
                icon = {},
                modifier = Modifier.heightIn(min = 48.dp),
            ) {
                Text(stringResource(label), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** One of a few choices next to each other, all of the same width. */
@Composable
private fun ChipRow(content: @Composable (Modifier) -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        content(Modifier.weight(1f).heightIn(min = 48.dp))
    }
}

@Composable
private fun OptionChip(label: String, selected: Boolean, enabled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        enabled = enabled,
        label = {
            Text(
                label,
                textAlign = TextAlign.Center,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.fillMaxWidth(),
            )
        },
        modifier = modifier,
    )
}

@Composable
private fun LabeledSlider(
    label: String,
    value: String,
    position: Float,
    range: ClosedFloatingPointRange<Float>,
    enabled: Boolean,
    onFinished: () -> Unit = {},
    onChange: (Float) -> Unit,
) {
    Column {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(label, style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
            Text(
                value,
                style = MaterialTheme.typography.labelLarge,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.primary,
            )
        }
        Slider(
            value = position.coerceIn(range),
            onValueChange = onChange,
            onValueChangeFinished = onFinished,
            valueRange = range,
            enabled = enabled,
        )
    }
}

private fun percent(value: Double) = "${(value * 100).roundToInt()}%"

/** 100 % is easy to hit. */
private fun snapped(zoom: Double) = if (abs(zoom - 1) < 0.015) 1.0 else zoom

/** Each step of a size slider changes the size by the same proportion. */
@Composable
private fun SizeSlider(label: Int, zoom: Double, smallest: Double, enabled: Boolean, onChange: (Double) -> Unit) {
    val whole = ln(ClipEdit.MAX_ZOOM / smallest)
    LabeledSlider(
        label = stringResource(label),
        value = percent(zoom),
        position = (ln(zoom / smallest) / whole).toFloat(),
        range = 0f..1f,
        enabled = enabled,
    ) { onChange(snapped(smallest * (ClipEdit.MAX_ZOOM / smallest).pow(it.toDouble()))) }
}

@Composable
private fun FitControls(edit: ClipEdit, video: StudioVideoInfo, enabled: Boolean, onEvent: (BridgeUiEvent) -> Unit) {
    val fit = fitZoom(video)
    val centered = edit.framed && edit.framing.offsetX == 0.0 && edit.framing.offsetY == 0.0
    fun change(next: ClipEdit) = onEvent(BridgeUiEvent.StudioEditChanged(next))
    ChipRow { modifier ->
        OptionChip(stringResource(R.string.studio_fit_original), !edit.framed, enabled, modifier) {
            change(edit.copy(framed = false, framing = PanelFraming()))
        }
        OptionChip(stringResource(R.string.studio_fit_fill), centered && edit.framing.zoom == 1.0, enabled, modifier) {
            change(edit.copy(framed = true, framing = PanelFraming()))
        }
        OptionChip(stringResource(R.string.studio_fit_whole), centered && edit.framing.zoom == fit, enabled, modifier) {
            change(edit.copy(framed = true, framing = PanelFraming(zoom = fit)))
        }
    }
    SizeSlider(R.string.studio_fit_size, edit.framing.zoom, fit / 2, enabled) {
        change(edit.copy(framed = true, framing = edit.framing.copy(zoom = it)))
    }
    val drawn = edit.drawn(0, video)
    val showsBackground = edit.framed && (
        drawn.x > 0.5 || drawn.y > 0.5 ||
            drawn.x + drawn.width < StudioCanvas.WIDTH - 0.5 || drawn.y + drawn.height < StudioCanvas.HEIGHT - 0.5
        )
    Text(stringResource(R.string.studio_fit_background), style = MaterialTheme.typography.labelLarge)
    ChipRow { modifier ->
        OptionChip(stringResource(R.string.studio_fit_blur), edit.blurredBackground, enabled && showsBackground, modifier) {
            change(edit.copy(blurredBackground = true))
        }
        OptionChip(stringResource(R.string.studio_fit_black), !edit.blurredBackground, enabled && showsBackground, modifier) {
            change(edit.copy(blurredBackground = false))
        }
    }
    Hint(if (edit.framed) R.string.studio_fit_hint else R.string.studio_fit_original_hint)
}

@Composable
private fun Hint(text: Int) {
    Text(
        stringResource(text),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun panelName(edit: ClipEdit, index: Int): String {
    val last = edit.collageVideos.size
    val columns = edit.layout == CollageLayout.COLUMNS
    return stringResource(
        when {
            index == 0 -> if (columns) R.string.studio_panel_left else R.string.studio_panel_top
            index == last -> if (columns) R.string.studio_panel_right else R.string.studio_panel_bottom
            else -> R.string.studio_panel_middle
        },
    )
}

@Composable
private fun PanelControls(state: BridgeUiState, enabled: Boolean, onEvent: (BridgeUiEvent) -> Unit) {
    val edit = state.studioEdit
    val selected = state.studioPanel
    fun change(framing: PanelFraming) = onEvent(
        BridgeUiEvent.StudioEditChanged(edit.copy(panels = edit.panels.mapIndexed { i, one -> if (i == selected) framing else one })),
    )
    ChipRow { modifier ->
        for (index in 0..edit.collageVideos.size) {
            OptionChip(panelName(edit, index), index == selected, enabled, modifier) {
                onEvent(BridgeUiEvent.StudioPanelSelected(index))
            }
        }
    }
    SizeSlider(R.string.studio_panel_zoom, edit.panels[selected].zoom, 1.0, enabled) {
        change(edit.panels[selected].copy(zoom = it))
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) { Hint(R.string.studio_fit_hint) }
        TextButton(
            onClick = { change(PanelFraming()) },
            enabled = enabled && edit.panels[selected] != PanelFraming(),
            modifier = Modifier.heightIn(min = 48.dp),
        ) { Text(stringResource(R.string.studio_panel_reset)) }
    }
}

@Composable
private fun MotionControls(
    edit: ClipEdit,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    enabled: Boolean,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    val curves = listOf(
        MotionCurve.LINEAR to R.string.studio_curve_linear,
        MotionCurve.EASE_OUT to R.string.studio_curve_fast_start,
        MotionCurve.EASE_IN to R.string.studio_curve_fast_end,
        MotionCurve.EASE_IN_OUT to R.string.studio_curve_smooth_s,
    )
    curves.chunked(2).forEach { pair ->
        ChipRow { modifier ->
            pair.forEach { (curve, label) ->
                OptionChip(stringResource(label), edit.curve == curve, enabled, modifier) {
                    onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(curve = curve), replay = true))
                }
            }
        }
    }
    val bends = edit.curve != MotionCurve.LINEAR
    LabeledSlider(
        label = stringResource(R.string.studio_curve_strength),
        value = if (bends) percent(edit.strength) else stringResource(R.string.studio_curve_off),
        position = edit.strength.toFloat(),
        range = ClipEdit.MIN_STRENGTH.toFloat()..ClipEdit.MAX_STRENGTH.toFloat(),
        enabled = enabled && bends,
        onFinished = { onEvent(BridgeUiEvent.StudioEditChanged(edit, replay = true)) },
    ) { onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(strength = it.toDouble()))) }
    CurveGraph(edit, plan, moment)
    Hint(
        when (edit.curve) {
            MotionCurve.LINEAR -> R.string.studio_curve_linear_hint
            MotionCurve.EASE_OUT -> R.string.studio_curve_fast_start_hint
            MotionCurve.EASE_IN -> R.string.studio_curve_fast_end_hint
            MotionCurve.EASE_IN_OUT -> R.string.studio_curve_smooth_s_hint
        },
    )
}

/** Time from left to right, the way through the video from bottom to top. Gold marks the main frame. */
@Composable
private fun CurveGraph(edit: ClipEdit, plan: StudioTrimPlan, moment: PlayedMoment?) {
    val line = MaterialTheme.colorScheme.primary
    val length = (plan.clipDurationMs / 1000.0).coerceAtLeast(0.1)
    val cover = plan.keyframeOffsetSec
    Canvas(
        Modifier
            .fillMaxWidth()
            .height(76.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.65f))
            .padding(10.dp),
    ) {
        fun point(time: Double) = Offset(
            (time / length).toFloat() * size.width,
            (1 - edit.sourceTime(length, cover, time) / length).toFloat() * size.height,
        )
        drawLine(MainFrameGold, Offset(point(cover).x, 0f), Offset(point(cover).x, size.height), 2.dp.toPx())
        val path = Path().apply {
            for (step in 0..60) point(length * step / 60).let { if (step == 0) moveTo(it.x, it.y) else lineTo(it.x, it.y) }
        }
        drawPath(path, line, style = Stroke(2.5.dp.toPx()))
        moment?.let {
            drawCircle(Color.White, 7.dp.toPx(), point(it.time))
            drawCircle(line, 5.dp.toPx(), point(it.time))
        }
    }
}

@Composable
private fun CollageControls(
    edit: ClipEdit,
    video: StudioVideoInfo,
    enabled: Boolean,
    onPickCollageVideo: (Int?) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    if (edit.isCollage) {
        Choice(
            labels = listOf(R.string.studio_collage_stacked, R.string.studio_collage_side_by_side),
            selected = edit.layout.ordinal,
            enabled = enabled,
        ) { onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(layout = CollageLayout.entries[it]))) }
        (listOf(video) + edit.collageVideos).forEachIndexed { index, one ->
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(
                    panelName(edit, index),
                    style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.width(64.dp),
                )
                Text(
                    one.displayName,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (index > 0) {
                    TextButton(onClick = { onPickCollageVideo(index) }, enabled = enabled, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text(stringResource(R.string.studio_collage_change))
                    }
                    IconButton(onClick = { onEvent(BridgeUiEvent.StudioCollageVideoRemoved(index)) }, enabled = enabled) {
                        Icon(Icons.Rounded.Close, contentDescription = stringResource(R.string.studio_collage_remove))
                    }
                }
            }
        }
    }
    if (edit.collageVideos.size < ClipEdit.MAX_VIDEOS - 1) {
        OutlinedButton(
            onClick = { onPickCollageVideo(null) },
            enabled = enabled,
            shape = RoundedCornerShape(14.dp),
            modifier = Modifier.fillMaxWidth().height(48.dp),
        ) {
            Icon(Icons.Rounded.Add, contentDescription = null, Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
            Text(stringResource(R.string.studio_collage_add))
        }
    }
    Hint(R.string.studio_collage_hint)
}
