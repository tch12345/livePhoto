package com.livephotostudio.bridge.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.HelpOutline
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight

/** The one card style every screen shares. */
@Composable
fun AppCard(
    modifier: Modifier = Modifier,
    padding: Dp = 14.dp,
    spacing: Dp = 0.dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(App.colors.card).padding(padding),
        verticalArrangement = Arrangement.spacedBy(spacing),
        content = content,
    )
}

/** "?" that keeps a long explanation one tap away, so the screen itself shows one short line. */
@Composable
fun HelpTip(textRes: Int) {
    var isShowing by remember { mutableStateOf(false) }
    Box {
        SymbolButton(
            Icons.AutoMirrored.Outlined.HelpOutline,
            stringResource(R.string.help_label),
            onClick = { isShowing = true },
            color = App.colors.secondary,
            size = 17.dp,
        )
        DropdownMenu(
            expanded = isShowing,
            onDismissRequest = { isShowing = false },
            shape = RoundedCornerShape(14.dp),
            containerColor = App.colors.card,
        ) {
            Text(
                stringResource(textRes),
                style = Type.subheadline,
                modifier = Modifier.widthIn(max = 300.dp).padding(horizontal = 16.dp, vertical = 8.dp),
            )
        }
    }
}

/** A closed row that opens to show details. */
@Composable
fun FoldOut(
    title: String,
    isOpen: Boolean,
    onToggle: () -> Unit,
    content: @Composable () -> Unit,
) {
    val turn by animateFloatAsState(if (isOpen) 90f else 0f, label = "chevron")
    Column {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onToggle,
            ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(title, style = Type.subheadline, modifier = Modifier.weight(1f))
            Icon(
                Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                contentDescription = null,
                modifier = Modifier.size(20.dp).rotate(turn),
            )
        }
        AnimatedVisibility(isOpen) { Box(Modifier.padding(top = 6.dp)) { content() } }
    }
}

/** A name on the left, its value on the right. */
@Composable
fun ValueRow(title: String, value: String) {
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
    ) {
        Text(title, style = Type.caption, modifier = Modifier.weight(1f))
        Text(value, style = Type.caption.digits(), color = App.colors.secondary)
    }
}

/** A symbol in its colour, then a title and an optional line below it. */
@Composable
fun NoticeRow(icon: ImageVector, color: Color, title: String, detail: String? = null) {
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(icon, null, tint = color, modifier = Modifier.size(20.dp))
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = if (detail == null) Type.subheadline else Type.subheadline.weight(FontWeight.Medium))
            if (detail != null) Text(detail, style = Type.caption, color = App.colors.secondary)
        }
    }
}

/** One action: icon, title and a single line. The full explanation is behind "?". */
@Composable
fun ActionCard(
    icon: ImageVector,
    title: String,
    subtitle: String,
    helpRes: Int,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    AppCard(modifier, padding = 12.dp) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(
                Modifier.weight(1f).heightIn(min = 52.dp).clip(RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button, onClick = onClick),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(32.dp), contentAlignment = Alignment.Center) {
                    Icon(icon, null, tint = App.colors.accent, modifier = Modifier.size(24.dp))
                }
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(title, style = Type.headline)
                    Text(subtitle, style = Type.caption, color = App.colors.secondary)
                }
            }
            HelpTip(helpRes)
        }
    }
}

/** The title of a page and its buttons: large below the buttons on a phone, small between them on a wide screen. */
@Composable
fun PageHeader(title: String, isWide: Boolean, actions: (@Composable RowScope.() -> Unit)? = null) {
    val buttons: @Composable (Modifier) -> Unit = { modifier ->
        if (actions != null) {
            Row(
                modifier.border(0.5.dp, App.colors.separator, CircleShape).clip(CircleShape)
                    .background(App.colors.card.copy(alpha = 0.6f)).padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                content = actions,
            )
        }
    }
    if (isWide) {
        Box(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 16.dp)) {
            Text(title, style = Type.headline, modifier = Modifier.align(Alignment.Center).semantics { heading() })
            buttons(Modifier.align(Alignment.CenterEnd))
        }
    } else {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
            Box(Modifier.fillMaxWidth().heightIn(min = 44.dp), contentAlignment = Alignment.CenterEnd) { buttons(Modifier) }
            Text(
                title,
                style = Type.largeTitle,
                modifier = Modifier.padding(top = 3.dp, bottom = 8.dp).semantics { heading() },
            )
        }
    }
}

/**
 * Items side by side, or below each other as soon as one of them would not fit. They share the width equally, or keep
 * their own ([fill] = false): then the first and the last one stand at the edges.
 */
@Composable
fun RowOrStack(
    modifier: Modifier = Modifier,
    spacing: Dp = 8.dp,
    fill: Boolean = true,
    content: @Composable () -> Unit,
) {
    Layout(content, modifier) { parts, constraints ->
        val gap = spacing.roundToPx()
        val width = constraints.maxWidth
        val share = (width - gap * (parts.size - 1)) / parts.size
        val fits = parts.all { it.maxIntrinsicWidth(constraints.maxHeight) <= share }
        val each = if (fits) share else width
        val placed = parts.map { it.measure(constraints.copy(minWidth = if (fill) each else 0, maxWidth = each, minHeight = 0)) }
        val height = if (fits) placed.maxOf { it.height } else placed.sumOf { it.height } + gap * (parts.size - 1)
        layout(width, height) {
            var top = 0
            placed.forEachIndexed { index, one ->
                when {
                    !fits -> one.placeRelative((width - one.width) / 2, top)
                    fill -> one.placeRelative(index * (share + gap), 0)
                    else -> one.placeRelative(index * (width - one.width) / (parts.size - 1).coerceAtLeast(1), 0)
                }
                top += one.height + gap
            }
        }
    }
}
