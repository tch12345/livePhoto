package com.livephotostudio.bridge.ui.components

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.weight
import kotlin.math.min
import kotlin.math.roundToInt

/** Draws one line smaller when it does not fit, instead of cutting or wrapping it. */
fun Modifier.shrinkToFit(): Modifier = layout { measurable, constraints ->
    val placed = measurable.measure(Constraints())
    val scale = if (placed.width > constraints.maxWidth) constraints.maxWidth.toFloat() / placed.width else 1f
    val width = (placed.width * scale).roundToInt().coerceIn(constraints.minWidth, constraints.maxWidth)
    val height = (placed.height * scale).roundToInt().coerceIn(constraints.minHeight, constraints.maxHeight)
    layout(width, height) {
        placed.placeWithLayer(((width - placed.width * scale) / 2).roundToInt(), ((height - placed.height * scale) / 2).roundToInt()) {
            scaleX = scale
            scaleY = scale
            transformOrigin = TransformOrigin(0f, 0f)
        }
    }
}

/** The one-of-several switch. */
@Composable
fun <T> Segmented(
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val colors = App.colors
    BoxWithConstraints(modifier.heightIn(min = 44.dp), contentAlignment = Alignment.Center) {
        val part = (maxWidth - 4.dp) / options.size
        val index = options.indexOfFirst { it.first == selected }.coerceAtLeast(0)
        val place by animateDpAsState(part * index, label = "segment")
        Box(Modifier.fillMaxWidth().height(32.dp).background(colors.fill, CircleShape))
        Box(
            Modifier.fillMaxWidth().padding(horizontal = 2.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            Box(
                Modifier.offset(x = place).width(part).height(28.dp)
                    .shadow(1.dp, CircleShape).background(colors.segment, CircleShape),
            )
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 2.dp).selectableGroup()) {
            for ((value, title) in options) {
                val isSelected = value == selected
                Box(
                    Modifier.width(part).height(44.dp).selectable(
                        selected = isSelected,
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        enabled = enabled,
                        role = Role.RadioButton,
                        onClick = { if (!isSelected) onSelect(value) },
                    ).padding(horizontal = 6.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        title,
                        style = Type.footnote.copy(fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium),
                        color = colors.label,
                        maxLines = 1,
                        softWrap = false,
                        modifier = Modifier.shrinkToFit(),
                    )
                }
            }
        }
    }
}

/** Follows one finger from the first touch, so the page never takes the movement for scrolling. */
suspend fun PointerInputScope.holdAndDrag(
    onStart: (x: Float, y: Float) -> Boolean,
    onMove: (x: Float, y: Float) -> Unit,
    onEnd: () -> Unit,
) = awaitEachGesture {
    val down = awaitFirstDown()
    if (!onStart(down.position.x, down.position.y)) return@awaitEachGesture
    down.consume()
    try {
        while (true) {
            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
            if (!change.pressed) break
            change.consume()
            onMove(change.position.x, change.position.y)
        }
    } finally {
        onEnd()
    }
}

/** [value] runs from 0 to 1. The thumb follows the finger from where it was touched. */
@Composable
fun AppSlider(
    value: Float,
    onChange: (Float) -> Unit,
    label: String,
    valueText: String,
    modifier: Modifier = Modifier,
    color: Color = App.colors.accent,
    enabled: Boolean = true,
    onHold: (Boolean) -> Unit = {},
) {
    val colors = App.colors
    val shown by rememberUpdatedState(value.coerceIn(0f, 1f))
    val change by rememberUpdatedState(onChange)
    val hold by rememberUpdatedState(onHold)
    BoxWithConstraints(
        modifier
            .height(44.dp)
            .semantics {
                contentDescription = label
                stateDescription = valueText
                progressBarRangeInfo = ProgressBarRangeInfo(shown, 0f..1f)
                if (enabled) setProgress { target -> change(target.coerceIn(0f, 1f)); true } else disabled()
            }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                val thumb = 38.dp.toPx()
                var grip = 0f
                fun at(x: Float) = ((x - grip - thumb / 2) / (size.width - thumb)).coerceIn(0f, 1f)
                holdAndDrag(
                    onStart = { x, _ ->
                        val middle = thumb / 2 + shown * (size.width - thumb)
                        // A touch beside the thumb brings the thumb there.
                        grip = if (kotlin.math.abs(x - middle) <= thumb / 2 + 6.dp.toPx()) x - middle else 0f
                        hold(true)
                        if (grip == 0f) change(at(x))
                        true
                    },
                    onMove = { x, _ -> change(at(x)) },
                    onEnd = { hold(false) },
                )
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        val room = maxWidth - 38.dp
        Box(Modifier.fillMaxWidth().height(6.dp).background(colors.fill, CircleShape))
        Box(Modifier.width(room * shown + 19.dp).height(6.dp).background(color, CircleShape))
        Box(
            Modifier.offset(x = room * shown).size(38.dp, 24.dp)
                .shadow(3.dp, CircleShape).background(Color.White, CircleShape)
                .border(0.5.dp, Color.Black.copy(alpha = 0.12f), CircleShape),
        )
    }
}

@Composable
fun AppSwitch(checked: Boolean, onChange: (Boolean) -> Unit, label: String, enabled: Boolean = true) {
    val colors = App.colors
    val place by animateDpAsState(if (checked) 22.dp else 2.dp, label = "switch")
    Box(
        Modifier.size(64.dp, 44.dp)
            .toggleable(
                value = checked,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = onChange,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(Modifier.size(64.dp, 28.dp).background(if (checked) colors.green else colors.switchOff, CircleShape))
        Box(Modifier.offset(x = place).size(40.dp, 24.dp).shadow(1.dp, CircleShape).background(Color.White, CircleShape))
    }
}

enum class PillStyle { PRIMARY, GREY, TINTED }

/** The only button shape of the app: blue for the main action, grey for all others. */
@Composable
fun PillButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    style: PillStyle = PillStyle.GREY,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    height: Dp = 44.dp,
    textStyle: TextStyle = Type.subheadline.weight(FontWeight.Medium),
    color: Color? = null,
    padding: Dp = 14.dp,
) {
    val colors = App.colors
    val ink = color ?: if (style == PillStyle.PRIMARY) Color.White else colors.accent
    val ground = when (style) {
        PillStyle.PRIMARY -> colors.accent
        PillStyle.GREY -> colors.fill
        PillStyle.TINTED -> colors.accent.copy(alpha = 0.18f)
    }
    Row(
        modifier.alpha(if (enabled) 1f else 0.4f).heightIn(min = height).clip(CircleShape).background(ground)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(PaddingValues(horizontal = padding, vertical = 6.dp)),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, tint = ink, modifier = Modifier.size(20.dp))
        Text(
            text, style = textStyle, color = ink, textAlign = TextAlign.Center,
            maxLines = 1, softWrap = false, modifier = Modifier.shrinkToFit(),
        )
    }
}

/** A symbol without a frame. Its touch area is always 44 dp. */
@Composable
fun SymbolButton(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    color: Color = App.colors.accent,
    size: Dp = 20.dp,
    enabled: Boolean = true,
) {
    Box(
        modifier.size(44.dp).clip(CircleShape).clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, label, tint = color, modifier = Modifier.size(size).alpha(if (enabled) 1f else 0.4f))
    }
}
