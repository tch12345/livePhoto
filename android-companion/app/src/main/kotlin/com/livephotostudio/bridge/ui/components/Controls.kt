package com.livephotostudio.bridge.ui.components

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun <T> Segmented(
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    SingleChoiceSegmentedButtonRow(modifier) {
        options.forEachIndexed { index, (value, title) ->
            val isSelected = value == selected
            SegmentedButton(
                selected = isSelected,
                onClick = { if (!isSelected) onSelect(value) },
                enabled = enabled,
                shape = SegmentedButtonDefaults.itemShape(index = index, count = options.size),
                // The check mark would leave too little room for the words.
                icon = {},
            ) {
                Text(title, maxLines = 1, softWrap = false, modifier = Modifier.shrinkToFit())
            }
        }
    }
}

/** [value] runs from 0 to 1. */
@Composable
fun AppSlider(
    value: Float,
    onChange: (Float) -> Unit,
    label: String,
    valueText: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onHold: (Boolean) -> Unit = {},
) {
    var isHeld by remember { mutableStateOf(false) }
    val hold by rememberUpdatedState(onHold)
    // A slider can leave the page under the finger. Nothing may stay held then.
    DisposableEffect(Unit) { onDispose { if (isHeld) hold(false) } }
    Slider(
        value = value.coerceIn(0f, 1f),
        onValueChange = {
            if (!isHeld) {
                isHeld = true
                hold(true)
            }
            onChange(it)
        },
        modifier = modifier.semantics {
            contentDescription = label
            stateDescription = valueText
        },
        enabled = enabled,
        onValueChangeFinished = {
            isHeld = false
            hold(false)
        },
    )
}

@Composable
fun AppSwitch(checked: Boolean, onChange: (Boolean) -> Unit, label: String, enabled: Boolean = true) {
    Switch(
        checked = checked,
        onCheckedChange = onChange,
        enabled = enabled,
        modifier = Modifier.semantics { contentDescription = label },
    )
}

/** A filled button for the one main action of a page ([isMain]), a tonal one for all others. */
@Composable
fun ActionButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    isMain: Boolean = false,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    color: Color? = null,
) {
    val content: @Composable RowScope.() -> Unit = {
        if (icon != null) {
            Icon(icon, null, Modifier.size(ButtonDefaults.IconSize))
            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
        }
        Text(text, maxLines = 1, softWrap = false, modifier = Modifier.shrinkToFit())
    }
    val room = PaddingValues(horizontal = 16.dp, vertical = 8.dp)
    if (isMain) {
        Button(onClick, modifier.heightIn(min = 52.dp), enabled = enabled, contentPadding = room, content = content)
    } else {
        val colors = ButtonDefaults.filledTonalButtonColors(contentColor = color ?: MaterialTheme.colorScheme.onSecondaryContainer)
        FilledTonalButton(onClick, modifier.heightIn(min = 48.dp), enabled = enabled, colors = colors, contentPadding = room, content = content)
    }
}

@Composable
fun SymbolButton(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    color: Color = LocalContentColor.current,
    enabled: Boolean = true,
) {
    IconButton(onClick, modifier, enabled, IconButtonDefaults.iconButtonColors(contentColor = color)) { Icon(icon, label) }
}
