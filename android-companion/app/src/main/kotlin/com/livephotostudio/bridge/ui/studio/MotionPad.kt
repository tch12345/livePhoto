package com.livephotostudio.bridge.ui.studio

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ClipTrim
import com.livephotostudio.bridge.ui.components.PillButton
import com.livephotostudio.bridge.ui.components.PillStyle
import com.livephotostudio.bridge.ui.components.holdAndDrag
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.weight
import kotlin.math.abs

/**
 * One finger for two values: to the right a later main frame, up a longer clip. The green area is what the iPhone Lock
 * Screen likes. The same as `LiveAnimationXYPad.swift`. [onChange] gets the length and the main frame's place in it.
 */
@Composable
internal fun MotionPad(
    lengthSec: Double,
    minSec: Double,
    maxSec: Double,
    mainSec: Double,
    fps: Double,
    onChange: (Double, Double) -> Unit,
    onHold: (Boolean) -> Unit,
) {
    val colors = App.colors
    val haptics = LocalHapticFeedback.current
    val longest = maxOf(minSec + 0.1, maxSec)
    val leadIn = 14 / if (fps > 0) fps else 30.0
    val across = if (lengthSec > 0.01) (mainSec / lengthSec).coerceIn(0.0, 1.0) else 0.75
    val up = ((lengthSec - minSec) / (longest - minSec)).coerceIn(0.0, 1.0)
    fun isGood(length: Double, main: Double) = length in 1.499..3.001 && main >= leadIn - 0.02
    val good = isGood(lengthSec, mainSec)

    val change by rememberUpdatedState(onChange)
    val hold by rememberUpdatedState(onHold)
    val latest by rememberUpdatedState(lengthSec to mainSec)
    val limits by rememberUpdatedState(minSec to longest)
    var wasGood by remember { mutableStateOf(good) }

    val measurer = rememberTextMeasurer()
    val zoneText = stringResource(R.string.pad_zone)
    val xText = stringResource(R.string.pad_axis_x)
    val yText = stringResource(R.string.pad_axis_y)
    val padLabel = stringResource(R.string.pad_a11y)
    val moves = listOf(
        stringResource(R.string.pad_later) to (0.0 to 0.1),
        stringResource(R.string.pad_earlier) to (0.0 to -0.1),
        stringResource(R.string.pad_longer) to (0.1 to 0.0),
        stringResource(R.string.pad_shorter) to (-0.1 to 0.0),
    ).map { (label, step) ->
        CustomAccessibilityAction(label) {
            val length = (latest.first + step.first).coerceIn(limits.first, limits.second)
            change(length, (latest.second + step.second).coerceIn(0.0, length))
            true
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(
            Modifier.fillMaxWidth().height(148.dp)
                .semantics {
                    contentDescription = padLabel
                    stateDescription = "${ClipTrim.shortText(lengthSec)}, +${ClipTrim.shortText(mainSec)}"
                    customActions = moves
                }
                .background(colors.well, RoundedCornerShape(14.dp))
                .pointerInput(Unit) {
                    val pad = 14.dp.toPx()
                    fun follow(x: Float, y: Float) {
                        val right = ((x - pad) / (size.width - pad * 2)).coerceIn(0f, 1f).toDouble()
                        val high = (1 - (y - pad) / (size.height - pad * 2)).coerceIn(0f, 1f).toDouble()
                        val length = limits.first + high * (limits.second - limits.first)
                        change(length, right * length)
                        val nowGood = isGood(length, right * length)
                        if (nowGood && !wasGood) haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        wasGood = nowGood
                    }
                    holdAndDrag(
                        onStart = { x, y ->
                            hold(true)
                            follow(x, y)
                            true
                        },
                        onMove = ::follow,
                        onEnd = { hold(false) },
                    )
                },
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val pad = 14.dp.toPx()
                val width = size.width - pad * 2
                val height = size.height - pad * 2
                val line = 1.dp.toPx()
                fun y(length: Double) = pad + (1 - ((length - minSec) / (longest - minSec)).coerceIn(0.0, 1.0)).toFloat() * height
                val at = Offset(pad + across.toFloat() * width, pad + (1 - up).toFloat() * height)

                for (step in 1..3) {
                    val grid = colors.label.copy(alpha = 0.07f)
                    val x = pad + width * step / 4
                    val row = pad + height * step / 4
                    drawLine(grid, Offset(x, pad), Offset(x, pad + height), line)
                    drawLine(grid, Offset(pad, row), Offset(pad + width, row), line)
                }

                if (longest >= 1.5) {
                    val left = pad + (leadIn / maxOf(1.5, lengthSec)).coerceIn(0.15, 0.85).toFloat() * width
                    val top = y(3.0)
                    val zone = Size(maxOf(12.dp.toPx(), pad + width - left), maxOf(12.dp.toPx(), y(1.5) - top))
                    val corner = CornerRadius(10.dp.toPx())
                    drawRoundRect(colors.green.copy(alpha = 0.14f), Offset(left, top), zone, corner)
                    drawRoundRect(
                        colors.green.copy(alpha = 0.45f), Offset(left, top), zone, corner,
                        Stroke(1.2.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx()))),
                    )
                    val text = measurer.measure(zoneText, Type.caption2.weight(FontWeight.Bold), maxLines = 1)
                    drawText(text, colors.green.copy(alpha = 0.9f), Offset(left + 8.dp.toPx(), top + 6.dp.toPx()))
                }

                val way = Path().apply {
                    moveTo(pad, pad + height * 0.88f)
                    cubicTo(
                        pad + (at.x - pad) * 0.45f, pad + height * 0.85f,
                        pad + (at.x - pad) * 0.78f, at.y, at.x, at.y,
                    )
                }
                val state = if (good) colors.green else colors.orange
                drawPath(way, state.copy(alpha = 0.55f), style = Stroke(2.dp.toPx(), cap = StrokeCap.Round))

                val cross = colors.accent.copy(alpha = 0.32f)
                val dashes = PathEffect.dashPathEffect(floatArrayOf(3.dp.toPx(), 3.dp.toPx()))
                drawLine(cross, Offset(at.x, pad), Offset(at.x, pad + height), line, pathEffect = dashes)
                drawLine(cross, Offset(pad, at.y), Offset(pad + width, at.y), line, pathEffect = dashes)

                // Larger letters would cover the green area.
                val hint = Type.caption2.weight(FontWeight.Medium).let { it.copy(fontSize = it.fontSize * (minOf(fontScale, 1.2f) / fontScale)) }
                drawText(measurer.measure(yText, hint, maxLines = 1), colors.secondary, Offset(10.dp.toPx(), 8.dp.toPx()))
                val axis = measurer.measure(xText, hint, maxLines = 1)
                drawText(
                    axis, colors.secondary,
                    Offset(size.width - 10.dp.toPx() - axis.size.width, size.height - 8.dp.toPx() - axis.size.height),
                )

                val puck = 12.dp.toPx()
                val below = Offset(at.x, at.y + 2.dp.toPx())
                drawCircle(
                    Brush.radialGradient(
                        0.7f to Color.Black.copy(alpha = 0.25f), 1f to Color.Transparent, center = below, radius = puck * 1.4f,
                    ),
                    puck * 1.4f, below,
                )
                drawCircle(state, puck, at)
                drawCircle(Color.White, puck, at, style = Stroke(2.5.dp.toPx()))
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((title, length, share) in listOf(
                Triple(R.string.pad_short, 1.8, 0.72),
                Triple(R.string.pad_medium, 2.5, 0.75),
                Triple(R.string.pad_long, 3.0, 0.80),
            )) {
                val wanted = length.coerceIn(minSec, longest)
                val isSelected = abs(lengthSec - wanted) < 0.12 && abs(across - share) < 0.08
                PillButton(
                    stringResource(title),
                    onClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        onChange(wanted, wanted * share)
                    },
                    modifier = Modifier.weight(1f).semantics { selected = isSelected },
                    style = if (isSelected) PillStyle.TINTED else PillStyle.GREY,
                    textStyle = Type.caption.weight(FontWeight.SemiBold),
                    color = if (isSelected) colors.accent else colors.secondary,
                    padding = 8.dp,
                )
            }
        }
    }
}
