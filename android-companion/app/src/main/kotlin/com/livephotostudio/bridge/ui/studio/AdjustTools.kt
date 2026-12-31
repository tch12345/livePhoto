package com.livephotostudio.bridge.ui.studio

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Flip
import androidx.compose.material.icons.rounded.Rotate90DegreesCw
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.StudioCanvas
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.Turn
import com.livephotostudio.bridge.domain.fitZoom
import com.livephotostudio.bridge.domain.sourceMoment
import com.livephotostudio.bridge.domain.withFraming
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.components.ActionButton
import com.livephotostudio.bridge.ui.components.AppSlider
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.Segmented
import com.livephotostudio.bridge.ui.components.shrinkToFit
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import com.livephotostudio.core.CollageLayout
import com.livephotostudio.core.MotionCurve
import com.livephotostudio.core.PanelFraming
import com.livephotostudio.core.Playback
import com.livephotostudio.core.WakeFit
import com.livephotostudio.core.sourceMoments
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.roundToInt

private fun percent(value: Double) = "${(value * 100).roundToInt()}%"

/** A name, its slider and the value, on one line. */
@Composable
private fun SliderRow(
    label: String,
    value: Float,
    valueText: String,
    enabled: Boolean,
    onChange: (Float) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, style = MaterialTheme.typography.bodyMedium)
        AppSlider(value, onChange, label, valueText, Modifier.weight(1f), enabled = enabled, onHold = onHold)
        Text(
            valueText,
            style = MaterialTheme.typography.bodyMedium.digits(),
            color = App.colors.secondary,
            textAlign = TextAlign.End,
            modifier = Modifier.widthIn(min = 46.dp),
        )
    }
}

/** Size, position and background of the picture, or the videos of a collage. */
@Composable
internal fun FramingTools(
    state: BridgeUiState,
    video: StudioVideoInfo,
    enabled: Boolean,
    onAddVideo: () -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    val edit = state.studioEdit
    val panel = if (edit.isCollage) state.studioPanel else 0
    val framing = edit.framingOf(panel)
    fun frame(next: PanelFraming) = onEvent(BridgeUiEvent.StudioEditChanged(edit.withFraming(panel, next)))

    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val videos = listOf(video) + edit.collageVideos
            videos.indices.forEach { index ->
                val customCover = if (edit.isCollage) edit.panels.getOrNull(index)?.coverSec else null
                val slotLabel = if (customCover != null) {
                    "${panelName(edit, index)} · ${"%.2fs".format(customCover)}"
                } else {
                    panelName(edit, index)
                }
                VideoSlot(
                    picture = if (index == 0) state.studioCoverPreview else state.studioPanelStills.getOrNull(index - 1),
                    name = slotLabel,
                    isActive = edit.isCollage && index == panel,
                    enabled = enabled,
                    onClick = { onEvent(BridgeUiEvent.StudioPanelSelected(index)) },
                    modifier = Modifier.weight(1f),
                )
            }
            if (videos.size < ClipEdit.MAX_VIDEOS) AddSlot(enabled, onAddVideo, Modifier.weight(1f))
        }

        // Beside the videos, because it changes the selected one.
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (edit.isCollage) {
                ActionButton(
                    stringResource(R.string.collage_reset),
                    onClick = {
                        val reset = edit.withFraming(panel, PanelFraming())
                        onEvent(BridgeUiEvent.StudioEditChanged(if (panel == 0) reset.copy(turn = Turn()) else reset))
                    },
                    modifier = Modifier.weight(1f),
                    enabled = enabled && (framing != PanelFraming() || panel == 0 && !edit.turn.isNone),
                )
                if (panel > 0) {
                    ActionButton(
                        stringResource(R.string.collage_remove),
                        onClick = { onEvent(BridgeUiEvent.StudioCollageVideoRemoved(panel)) },
                        modifier = Modifier.weight(1f),
                        enabled = enabled,
                    )
                }
            } else {
                ActionButton(stringResource(R.string.adjust_fill), { frame(PanelFraming()) }, Modifier.weight(1f), enabled = enabled)
                ActionButton(stringResource(R.string.adjust_fit), { frame(PanelFraming(fitZoom(video))) }, Modifier.weight(1f), enabled = enabled)
            }
            // They turn the selected video.
            FilledTonalIconButton({ onEvent(BridgeUiEvent.StudioRotate) }, enabled = enabled) {
                Icon(Icons.Rounded.Rotate90DegreesCw, stringResource(R.string.adjust_turn))
            }
            FilledTonalIconButton({ onEvent(BridgeUiEvent.StudioFlip) }, enabled = enabled) {
                Icon(Icons.Rounded.Flip, stringResource(R.string.adjust_mirror))
            }
        }

        if (edit.isCollage) {
            Segmented(
                listOf(
                    CollageLayout.ROWS to stringResource(R.string.collage_stacked),
                    CollageLayout.COLUMNS to stringResource(R.string.collage_side_by_side),
                ),
                edit.layout,
                onSelect = { onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(layout = it))) },
                enabled = enabled,
            )
        }

        // Logarithmic, so each step changes the size by the same proportion.
        val smallest = if (edit.isCollage) 1.0 else fitZoom(video) / 2
        val range = ln(ClipEdit.LIMITS.maxZoom / smallest)
        SliderRow(
            stringResource(R.string.adjust_size),
            (ln(framing.zoom / smallest) / range).toFloat(),
            percent(framing.zoom),
            enabled,
            onChange = { frame(framing.copy(zoom = smallest * exp(it * range))) },
            onHold = onHold,
        )

        if (edit.isCollage) {
            val activeVideo = (listOf(video) + edit.collageVideos).getOrNull(panel) ?: video
            val panelDur = (activeVideo.durationMs / 1000.0).coerceAtLeast(0.1)
            val fallback = state.studioPlan?.let {
                if (panel == 0) it.keyframeMs / 1000.0 else (it.keyframeOffsetSec % panelDur)
            } ?: 0.0
            val currentCover = (framing.coverSec ?: fallback).coerceIn(0.0, panelDur)
            SliderRow(
                stringResource(R.string.collage_cover_frame),
                (currentCover / panelDur).toFloat().coerceIn(0f, 1f),
                "%.2fs".format(currentCover),
                enabled,
                onChange = { ratio ->
                    val nextSec = ((ratio * panelDur) * 1000.0).roundToInt() / 1000.0
                    frame(framing.copy(coverSec = nextSec.coerceIn(0.0, panelDur)))
                },
                onHold = onHold,
            )
        }

        if (!edit.isCollage) {
            val drawn = edit.drawn(0, video)
            val isVisible = drawn.x > 0.5 || drawn.y > 0.5 ||
                drawn.x + drawn.width < StudioCanvas.WIDTH - 0.5 || drawn.y + drawn.height < StudioCanvas.HEIGHT - 0.5
            Row(
                Modifier.alpha(if (isVisible) 1f else 0.45f),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.weight(1f)) {
                    Text(
                        stringResource(R.string.adjust_background),
                        style = MaterialTheme.typography.bodyMedium, maxLines = 1, softWrap = false, modifier = Modifier.shrinkToFit(),
                    )
                }
                Segmented(
                    listOf(true to stringResource(R.string.adjust_blur), false to stringResource(R.string.adjust_black)),
                    edit.blurredBackground,
                    onSelect = { onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(blurredBackground = it))) },
                    modifier = Modifier.widthIn(max = 200.dp),
                    enabled = enabled && isVisible,
                )
            }
        }
    }
}

@Composable
private fun panelName(edit: ClipEdit, index: Int): String {
    val last = edit.collageVideos.size
    val columns = edit.layout == CollageLayout.COLUMNS
    return stringResource(
        when {
            !edit.isCollage -> R.string.collage_main
            index == 0 -> if (columns) R.string.collage_left else R.string.collage_top
            index == last -> if (columns) R.string.collage_right else R.string.collage_bottom
            else -> R.string.collage_middle
        },
    )
}

@Composable
private fun VideoSlot(
    picture: Bitmap?,
    name: String,
    isActive: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
) {
    val shape = RoundedCornerShape(10.dp)
    Box(
        modifier.height(60.dp).clip(shape).background(Color.Black)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { selected = isActive },
    ) {
        if (picture != null) Image(picture.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        Text(
            name,
            style = MaterialTheme.typography.labelSmall.weight(FontWeight.SemiBold),
            color = Color.White,
            modifier = Modifier.align(Alignment.BottomStart).padding(5.dp)
                .background(Color.Black.copy(alpha = 0.6f), CircleShape).padding(horizontal = 6.dp, vertical = 2.dp),
        )
        if (isActive) Box(Modifier.fillMaxSize().border(2.5.dp, App.colors.accent, shape))
    }
}

@Composable
private fun AddSlot(enabled: Boolean, onClick: () -> Unit, modifier: Modifier) {
    val dash = App.colors.secondary.copy(alpha = 0.27f)
    Column(
        modifier.heightIn(min = 60.dp).clip(RoundedCornerShape(10.dp))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .drawBehind {
                drawRoundRect(
                    dash,
                    cornerRadius = CornerRadius(10.dp.toPx()),
                    style = Stroke(1.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx()))),
                )
            },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Icon(Icons.Rounded.Add, null, tint = App.colors.accent, modifier = Modifier.size(20.dp))
        Text(stringResource(R.string.collage_add), style = MaterialTheme.typography.bodySmall, color = App.colors.accent, textAlign = TextAlign.Center)
    }
}

/** How the speed changes on the way to the main frame, and in which direction the clip plays. */
@Composable
internal fun MotionTools(
    state: BridgeUiState,
    plan: StudioTrimPlan,
    moment: PlayedMoment?,
    enabled: Boolean,
    onEvent: (BridgeUiEvent) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    val edit = state.studioEdit
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Segmented(
            listOf(
                null to stringResource(R.string.curve_linear),
                MotionCurve.EASE_OUT to stringResource(R.string.curve_fast_start),
                MotionCurve.EASE_IN to stringResource(R.string.curve_fast_end),
                MotionCurve.EASE_IN_OUT to stringResource(R.string.curve_smooth),
            ),
            if (edit.changesSpeed) edit.curve else null,
            onSelect = { curve ->
                val next = when {
                    curve == null -> edit.copy(strength = 0.0)
                    edit.changesSpeed -> edit.copy(curve = curve)
                    else -> edit.copy(curve = curve, strength = ClipEdit.NEW_STRENGTH)
                }
                onEvent(BridgeUiEvent.StudioEditChanged(next, replay = true))
            },
            enabled = enabled,
        )

        MotionGraph(
            edit = state.activeEdit,
            plan = plan,
            needed = state.neededLeadIn(plan),
            moment = moment,
            enabled = enabled,
            onDrag = { nextStrength, nextKeyMs ->
                onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(strength = nextStrength)))
                onEvent(BridgeUiEvent.StudioKeyframeChanged(nextKeyMs))
            },
            onHold = { held ->
                onHold(held)
                if (!held && state.studioPlayback == null) onEvent(BridgeUiEvent.StudioReplay)
            },
        )

        SliderRow(
            stringResource(R.string.adjust_strength),
            (edit.strength / ClipEdit.LIMITS.maxStrength).toFloat(),
            percent(edit.strength),
            enabled,
            onChange = {
                // Steps of 5%.
                onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(strength = (it * ClipEdit.LIMITS.maxStrength * 20).roundToInt() / 20.0)))
            },
            onHold = { held ->
                onHold(held)
                if (!held && state.studioPlayback == null) onEvent(BridgeUiEvent.StudioReplay)
            },
        )

        // The videos of a collage always play forward.
        Row(
            Modifier.alpha(if (enabled && edit.isCollage) 0.45f else 1f),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(stringResource(R.string.playback_title), style = MaterialTheme.typography.bodyMedium)
            Segmented(
                listOf(
                    Playback.FORWARD to stringResource(R.string.playback_forward),
                    Playback.REVERSE to stringResource(R.string.playback_reverse),
                    Playback.BOOMERANG to stringResource(R.string.playback_bounce),
                ),
                edit.direction,
                onSelect = { onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(playback = it), replay = true)) },
                modifier = Modifier.weight(1f),
                enabled = enabled && !edit.isCollage,
            )
            HelpTip(R.string.playback_help)
        }

        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(stringResource(R.string.fit_wake_title), style = MaterialTheme.typography.bodyMedium)
            Segmented(
                listOf(
                    WakeFit.OFF to stringResource(R.string.fit_wake_off),
                    WakeFit.CLIP to stringResource(R.string.fit_wake_clip),
                    WakeFit.WAKE to stringResource(R.string.fit_wake_wake),
                ),
                edit.wakeFit,
                onSelect = { onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(wakeFit = it), replay = true)) },
                modifier = Modifier.weight(1f),
                enabled = enabled,
            )
            HelpTip(R.string.fit_wake_help)
        }

        if (edit.wakeFit != WakeFit.OFF) {
            val targetRange = (ClipEdit.LIMITS.wakeMaxTargetSec - ClipEdit.LIMITS.wakeMinTargetSec).toFloat()
            SliderRow(
                label = stringResource(R.string.fit_wake_target),
                value = ((edit.wakeTargetSec - ClipEdit.LIMITS.wakeMinTargetSec).toFloat() / targetRange).coerceIn(0f, 1f),
                valueText = String.format(java.util.Locale.US, "%.1fs", edit.wakeTargetSec),
                enabled = enabled,
                onChange = {
                    val next = ((ClipEdit.LIMITS.wakeMinTargetSec + it * targetRange) * 10).roundToInt() / 10.0
                    onEvent(BridgeUiEvent.StudioEditChanged(edit.copy(wakeTargetSec = next)))
                },
                onHold = { held ->
                    onHold(held)
                    if (!held && state.studioPlayback == null) onEvent(BridgeUiEvent.StudioReplay)
                },
            )
            Text(stringResource(R.string.fit_wake_note), style = MaterialTheme.typography.bodySmall, color = App.colors.secondary)
        }
    }
}

@Composable
private fun AxisHint(text: Int, color: Color, modifier: Modifier) =
    Text(stringResource(text), modifier.padding(horizontal = 16.dp, vertical = 14.dp), color, style = MaterialTheme.typography.labelSmall)

/** Interactive 2D motion curve: drag X to move the main frame, Y to bend curve strength. */
@Composable
private fun MotionGraph(
    edit: ClipEdit,
    plan: StudioTrimPlan,
    /** The share of the clip that has to pass before the main frame. */
    needed: Double,
    moment: PlayedMoment?,
    enabled: Boolean,
    onDrag: (Double, Long) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    val colors = App.colors
    val length = (plan.clipDurationMs / 1000.0).coerceAtLeast(0.1)
    val cover = plan.keyframeOffsetSec.coerceIn(0.0, length)
    val inSafe = cover / length >= needed - 0.001
    val strength = edit.strength.coerceIn(0.0, ClipEdit.LIMITS.maxStrength)
    // Dragging changes these values. As keys of `pointerInput` they would end the drag after its first step.
    val latestPlan by rememberUpdatedState(plan)
    val latestShare by rememberUpdatedState(Offset((cover / length).toFloat(), (1.0 - strength / ClipEdit.LIMITS.maxStrength).toFloat()))
    val drag by rememberUpdatedState(onDrag)
    val hold by rememberUpdatedState(onHold)

    Box {
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(112.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(colors.well)
                .pointerInput(enabled) {
                    if (!enabled) return@pointerInput
                    val insetPx = 12.dp.toPx()
                    val hitRadiusPx = 36.dp.toPx()
                    fun applyOffset(pos: Offset) {
                        val innerW = (size.width - insetPx * 2f).coerceAtLeast(1f)
                        val innerH = (size.height - insetPx * 2f).coerceAtLeast(1f)
                        val nx = ((pos.x - insetPx) / innerW).coerceIn(0f, 1f).toDouble()
                        val ny = (1f - (pos.y - insetPx) / innerH).coerceIn(0f, 1f).toDouble()
                        val rawStrength = (ny * ClipEdit.LIMITS.maxStrength * 20).roundToInt() / 20.0
                        val nextStrength = if (rawStrength < 0.04) 0.0 else rawStrength.coerceIn(0.0, ClipEdit.LIMITS.maxStrength)
                        val nextKeyMs = latestPlan.startMs + (nx * latestPlan.clipDurationMs).toLong()
                        drag(nextStrength, nextKeyMs)
                    }
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val innerW = (size.width - insetPx * 2f).coerceAtLeast(1f)
                        val innerH = (size.height - insetPx * 2f).coerceAtLeast(1f)
                        val curX = insetPx + innerW * latestShare.x
                        val curY = insetPx + innerH * latestShare.y
                        val dx = down.position.x - curX
                        val dy = down.position.y - curY
                        if (dx * dx + dy * dy > hitRadiusPx * hitRadiusPx) return@awaitEachGesture
                        down.consume()
                        hold(true)
                        applyOffset(down.position)
                        try {
                            while (true) {
                                val event = awaitPointerEvent()
                                val change = event.changes.firstOrNull() ?: break
                                if (!change.pressed) break
                                change.consume()
                                applyOffset(change.position)
                            }
                        } finally {
                            hold(false)
                        }
                    }
                },
        ) {
            val inset = 12.dp.toPx()
            val width = (size.width - inset * 2).coerceAtLeast(1f)
            val height = (size.height - inset * 2).coerceAtLeast(1f)
            val safeX = inset + width * needed.toFloat().coerceIn(0f, 1f)
            val handleX = inset + width * (cover / length).toFloat()
            val handleY = inset + height * (1.0 - strength / ClipEdit.LIMITS.maxStrength).toFloat()

            // Green safe lead-in region (>= 14 frames before main frame)
            drawRect(
                color = colors.green.copy(alpha = 0.14f),
                topLeft = Offset(safeX, inset),
                size = Size((inset + width - safeX).coerceAtLeast(0f), height),
            )
            drawLine(
                colors.green.copy(alpha = 0.5f),
                Offset(safeX, inset),
                Offset(safeX, inset + height),
                1.2.dp.toPx(),
                pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx())),
            )
            // Crosshairs
            drawLine(
                colors.accent.copy(alpha = 0.45f),
                Offset(handleX, inset),
                Offset(handleX, inset + height),
                1.2.dp.toPx(),
                pathEffect = PathEffect.dashPathEffect(floatArrayOf(3.dp.toPx(), 3.dp.toPx())),
            )
            drawLine(
                colors.accent.copy(alpha = 0.35f),
                Offset(inset, handleY),
                Offset(inset + width, handleY),
                1.dp.toPx(),
                pathEffect = PathEffect.dashPathEffect(floatArrayOf(3.dp.toPx(), 3.dp.toPx())),
            )

            val curve = edit.curveTiming(length, cover)
            fun point(time: Double, shown: Double) = Offset(
                inset + width * (time / length).toFloat(),
                inset + height * (1 - edit.direction.sourceMoment(shown, length) / length).toFloat(),
            )
            val way = Path().apply {
                val times = (0..60).map { length * it / 60 }
                times.zip(sourceMoments(curve, times)).forEachIndexed { index, (time, shown) ->
                    val at = point(time, shown)
                    if (index == 0) moveTo(at.x, at.y) else lineTo(at.x, at.y)
                }
            }
            drawPath(way, colors.accent, style = Stroke(2.5.dp.toPx(), cap = StrokeCap.Round))
            if (moment != null) {
                val time = moment.time.coerceAtMost(length)
                val dot = point(time, curve.sourceMoment(time))
                drawCircle(colors.accent, 5.dp.toPx(), dot)
                drawCircle(Color.White, 5.dp.toPx(), dot, style = Stroke(1.5.dp.toPx()))
            }
            // Draggable handle puck
            val handleCenter = Offset(handleX, handleY)
            drawCircle(if (inSafe) colors.green else colors.yellow, 11.dp.toPx(), handleCenter)
            drawCircle(Color.White, 11.dp.toPx(), handleCenter, style = Stroke(2.5.dp.toPx()))
        }
        AxisHint(R.string.curve_axis_strength, colors.secondary, Modifier.align(Alignment.TopStart))
        AxisHint(R.string.curve_axis_cover, colors.secondary, Modifier.align(Alignment.BottomEnd))
        AxisHint(R.string.curve_safe_area, colors.green, Modifier.align(Alignment.TopCenter))
    }
}
