package com.livephotostudio.bridge.ui.studio

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Menu
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipTrim
import com.livephotostudio.bridge.domain.ClipTrim.Part
import com.livephotostudio.bridge.domain.ClipTrim.Span
import com.livephotostudio.bridge.media.Filmstrip
import com.livephotostudio.bridge.ui.components.RowOrStack
import com.livephotostudio.bridge.ui.components.holdAndDrag
import com.livephotostudio.bridge.ui.components.shrinkToFit
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight

private val HANDLE = 14.dp
private val INSET = ClipTrim.REACH.dp

/**
 * Trims the clip: two handles, the bar between them, and 0.1 s buttons for the last bit. The strip is a close-up around
 * the clip; the bar with small frames below it is the whole video. The same as `ClipTrimmer.swift`.
 */
@Composable
internal fun ClipTrimmer(
    trim: ClipTrim,
    span: Span,
    mainSec: Double,
    isIdeal: Boolean,
    /** Small frames of the whole video, as far as they are read. */
    filmstrip: List<Bitmap>,
    /** Normalized mono audio peaks across the video (0..1), empty when silent or muted. */
    waveform: List<Float> = emptyList(),
    onChange: (Span, Part) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    val colors = App.colors
    val haptics = LocalHapticFeedback.current
    val clipLabel = stringResource(R.string.timeline_clip)
    val latestTrim by rememberUpdatedState(trim)
    val latest by rememberUpdatedState(span)
    val change by rememberUpdatedState(onChange)
    val hold by rememberUpdatedState(onHold)
    var heldPart by remember { mutableStateOf<Part?>(null) }
    var heldView by remember { mutableStateOf<Span?>(null) }
    var isScrubbing by remember { mutableStateOf(false) }
    var zoomLevel by remember { mutableStateOf(1.0) }

    fun send(next: Span, part: Part) {
        if (next != latest) change(next, part)
    }

    fun nudge(part: Part, direction: Int) = send(latestTrim.moved(latest, part, direction * ClipTrim.NUDGE_STEP), part)

    val view = heldView?.let { ClipTrim.following(span, it) } ?: trim.closeUp(span, zoomLevel)

    @Composable
    fun time(seconds: Double, isHeld: Boolean, style: TextStyle) = Text(
        ClipTrim.shortText(seconds),
        style = style.digits().weight(FontWeight.SemiBold),
        color = if (isHeld) colors.accent else colors.label,
        maxLines = 1,
        softWrap = false,
    )

    @Composable
    fun nudgeButton(part: Part, direction: Int, title: String) {
        val label = if (direction < 0) "−0.1s" else "+0.1s"
        Box(
            Modifier.heightIn(min = 44.dp).widthIn(min = 48.dp).clip(RoundedCornerShape(10.dp)).background(colors.well)
                .clickable(role = Role.Button) {
                    haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    nudge(part, direction)
                }
                .semantics { contentDescription = "$title $label" }
                .padding(horizontal = 4.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(label, style = Type.caption.digits().weight(FontWeight.SemiBold), color = colors.accent, maxLines = 1, softWrap = false)
        }
    }

    @Composable
    fun edge(part: Part, title: String, seconds: Double) = Row(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        nudgeButton(part, -1, title)
        Column(
            Modifier.widthIn(min = 40.dp).clearAndSetSemantics {},
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(title, style = Type.caption2, color = colors.secondary, maxLines = 1, softWrap = false)
            time(seconds, heldPart == part, Type.caption)
        }
        nudgeButton(part, 1, title)
    }

    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        // Above the strip, where the finger does not cover it. The buttons move the whole clip.
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            nudgeButton(Part.WINDOW, -1, clipLabel)
            Column(
                Modifier.weight(1f).clearAndSetSemantics {},
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Row(
                    Modifier.shrinkToFit(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    val whole = isScrubbing || heldPart == Part.WINDOW
                    time(span.start, whole || heldPart == Part.START, Type.body)
                    Text("→", style = Type.body.weight(FontWeight.SemiBold), color = colors.secondary)
                    time(span.end, whole || heldPart == Part.END, Type.body)
                }
                Text(
                    ClipTrim.shortText(span.length),
                    style = Type.caption.digits(),
                    color = if (isIdeal) colors.secondary else colors.orange,
                )
            }
            if (trim.hasOverview) {
                val zoomDesc = stringResource(R.string.timeline_zoom)
                Box(
                    Modifier.heightIn(min = 44.dp).widthIn(min = 40.dp).clip(RoundedCornerShape(10.dp))
                        .background(if (zoomLevel > 1.0) colors.accent.copy(alpha = 0.16f) else colors.well)
                        .clickable(role = Role.Button) {
                            zoomLevel = when (zoomLevel) {
                                1.0 -> 2.0
                                2.0 -> 4.0
                                else -> 1.0
                            }
                        }
                        .semantics { contentDescription = zoomDesc }
                        .padding(horizontal = 6.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text("${zoomLevel.toInt()}×", style = Type.caption.digits().weight(FontWeight.SemiBold), color = colors.accent)
                }
            }
            nudgeButton(Part.WINDOW, 1, clipLabel)
        }

        BoxWithConstraints(
            Modifier.fillMaxWidth().height(56.dp)
                .semantics(mergeDescendants = true) {
                    contentDescription = clipLabel
                    stateDescription = "${ClipTrim.timeText(span.start)} – ${ClipTrim.timeText(span.end)}"
                    customActions = listOf(
                        CustomAccessibilityAction("$clipLabel +0.1s") { nudge(Part.WINDOW, 1); true },
                        CustomAccessibilityAction("$clipLabel −0.1s") { nudge(Part.WINDOW, -1); true },
                    )
                }
                .pointerInput(Unit) {
                    val inset = INSET.toPx()
                    val width = size.width - inset * 2
                    var fromX = 0f
                    var from = latest
                    holdAndDrag(
                        onStart = { x, _ ->
                            val shown = latestTrim.closeUp(latest, zoomLevel)
                            fun at(sec: Double) = (width * ((sec - shown.start) / shown.length)).toFloat() / density
                            val part = ClipTrim.part((x - inset) / density, at(latest.start), at(latest.end))
                            if (part != null) {
                                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                fromX = x
                                from = latest
                                heldView = shown
                                heldPart = part
                                hold(true)
                            }
                            part != null
                        },
                        onMove = { x, _ ->
                            val part = heldPart
                            val shown = heldView
                            if (part != null && shown != null) {
                                send(latestTrim.moved(from, part, ((x - fromX) / width).toDouble() * shown.length), part)
                            }
                        },
                        onEnd = {
                            heldPart = null
                            heldView = null
                            hold(false)
                        },
                    )
                },
        ) {
            // Room on both sides keeps a handle's whole touch area inside the strip, away from the screen edge.
            val width = maxWidth - INSET * 2
            fun x(sec: Double) = INSET + width * ((sec - view.start) / view.length.coerceAtLeast(0.01)).toFloat()
            val startX = x(span.start)
            val endX = x(span.end)
            Box(
                Modifier.fillMaxSize().padding(horizontal = INSET - HANDLE)
                    .background(colors.well, RoundedCornerShape(10.dp)),
            )
            Box(
                Modifier.offset(x = startX).width((endX - startX).coerceAtLeast(1.dp)).fillMaxHeight()
                    .background(colors.accent.copy(alpha = if (heldPart == Part.WINDOW) 0.34f else 0.2f)),
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.align(Alignment.TopCenter).fillMaxWidth().height(3.dp).background(colors.accent))
                Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(3.dp).background(colors.accent))
                Icon(Icons.Rounded.Menu, null, tint = colors.accent, modifier = Modifier.size(16.dp))
            }
            Box(
                Modifier.offset(x = x(mainSec).coerceIn(startX + 1.dp, maxOf(startX + 1.dp, endX - 4.dp)))
                    .width(3.dp).fillMaxHeight().padding(vertical = 6.dp).background(colors.yellow, CircleShape),
            )
            Handle(isStart = true, isHeld = heldPart == Part.START, Modifier.offset(x = startX - HANDLE))
            Handle(isStart = false, isHeld = heldPart == Part.END, Modifier.offset(x = endX))
        }

        if (trim.hasOverview) {
            BoxWithConstraints(
                Modifier.fillMaxWidth().height(44.dp)
                    .clearAndSetSemantics {} // the strip above moves the same clip
                    .pointerInput(Unit) {
                        val inset = INSET.toPx()
                        val width = size.width - inset * 2
                        fun follow(x: Float) {
                            val middle = ((x - inset) / width).toDouble() * latestTrim.total
                            val start = middle - latest.length / 2
                            send(latestTrim.moved(latest, Part.WINDOW, start - latest.start), Part.WINDOW)
                        }
                        holdAndDrag(
                            onStart = { x, _ ->
                                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                isScrubbing = true
                                hold(true)
                                follow(x)
                                true
                            },
                            onMove = { x, _ -> follow(x) },
                            onEnd = {
                                isScrubbing = false
                                hold(false)
                            },
                        )
                    },
                contentAlignment = Alignment.CenterStart,
            ) {
                val width = maxWidth - INSET * 2
                val clip = maxOf(12.dp, width * (span.length / trim.total).toFloat())
                val place = (width - clip) * (span.start / (trim.total - span.length).coerceAtLeast(0.01)).toFloat()
                FilmstripBar(filmstrip, Modifier.fillMaxWidth().padding(horizontal = INSET).height(32.dp))
                val shape = RoundedCornerShape(6.dp)
                Box(
                    Modifier.offset(x = INSET + place).size(clip, if (isScrubbing) 44.dp else 38.dp)
                        .background(colors.accent.copy(alpha = 0.25f), shape).border(3.dp, colors.accent, shape),
                )
            }
        }

        if (waveform.isNotEmpty() && trim.total > 0.0) {
            WaveformBar(
                peaks = waveform,
                total = trim.total,
                span = span,
                mainSec = mainSec,
                modifier = Modifier.fillMaxWidth().padding(horizontal = INSET).height(18.dp),
            )
        }

        RowOrStack(fill = false) {
            edge(Part.START, stringResource(R.string.timeline_start), span.start)
            edge(Part.END, stringResource(R.string.timeline_end), span.end)
        }
    }
}

/** Has its full size from the start. Until its own frame is ready, a place shows the latest one. */
@Composable
private fun FilmstripBar(frames: List<Bitmap>, modifier: Modifier) = Row(
    modifier.clip(RoundedCornerShape(6.dp)).background(App.colors.label.copy(alpha = 0.12f)),
) {
    if (frames.isEmpty()) return@Row
    for (index in 0 until Filmstrip.FRAMES) {
        val frame = frames[minOf(index, frames.lastIndex)]
        Image(
            remember(frame) { frame.asImageBitmap() }, null,
            Modifier.weight(1f).fillMaxHeight(), contentScale = ContentScale.Crop,
        )
    }
}

@Composable
private fun WaveformBar(
    peaks: List<Float>,
    total: Double,
    span: Span,
    mainSec: Double,
    modifier: Modifier,
) {
    val accent = App.colors.accent
    val muted = App.colors.secondary.copy(alpha = 0.35f)
    val gold = App.colors.yellow
    Canvas(modifier.clearAndSetSemantics {}) {
        val count = peaks.size
        if (count == 0 || total <= 0.0) return@Canvas
        val step = size.width / count
        val barW = maxOf(1.5f, step * 0.6f)
        for (i in 0 until count) {
            val t = ((i + 0.5) / count) * total
            val inClip = t in span.start..span.end
            val barH = maxOf(2f, peaks[i].coerceIn(0f, 1f) * (size.height - 4f))
            val x = i * step + (step - barW) / 2f
            val y = (size.height - barH) / 2f
            drawRoundRect(
                color = if (inClip) accent.copy(alpha = 0.85f) else muted,
                topLeft = Offset(x, y),
                size = Size(barW, barH),
                cornerRadius = CornerRadius(barW / 2f, barW / 2f),
            )
        }
        val coverX = ((mainSec / total) * size.width).toFloat().coerceIn(0f, size.width)
        drawRect(
            color = gold.copy(alpha = 0.9f),
            topLeft = Offset(coverX - 1f, 1f),
            size = Size(2f, size.height - 2f),
        )
    }
}

/** Rounded on the outer side only, so handles and bar read as one frame. */
@Composable
private fun Handle(isStart: Boolean, isHeld: Boolean, modifier: Modifier) {
    val shape = if (isStart) {
        RoundedCornerShape(topStart = 8.dp, bottomStart = 8.dp)
    } else {
        RoundedCornerShape(topEnd = 8.dp, bottomEnd = 8.dp)
    }
    Box(
        modifier.width(HANDLE).fillMaxHeight().graphicsLayer { scaleY = if (isHeld) 1.12f else 1f }
            .background(App.colors.accent, shape),
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(3.dp, 20.dp).background(Color.White, CircleShape))
    }
}
