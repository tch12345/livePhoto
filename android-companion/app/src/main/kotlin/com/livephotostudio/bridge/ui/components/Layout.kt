package com.livephotostudio.bridge.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.HelpOutline
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RichTooltip
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import kotlinx.coroutines.launch

/** The one card style every screen shares. */
@Composable
fun AppCard(
    modifier: Modifier = Modifier,
    padding: Dp = 16.dp,
    spacing: Dp = 0.dp,
    content: @Composable ColumnScope.() -> Unit,
) = ElevatedCard(modifier.fillMaxWidth()) {
    Column(Modifier.fillMaxWidth().padding(padding), verticalArrangement = Arrangement.spacedBy(spacing), content = content)
}

/** "?" that keeps a long explanation one tap away, so the screen itself shows one short line. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HelpTip(vararg texts: Int) {
    val tip = rememberTooltipState(isPersistent = true)
    val scope = rememberCoroutineScope()
    val text = texts.map { stringResource(it) }.joinToString("\n\n")
    TooltipBox(TooltipDefaults.rememberRichTooltipPositionProvider(), { RichTooltip { Text(text) } }, tip) {
        SymbolButton(
            Icons.AutoMirrored.Outlined.HelpOutline, stringResource(R.string.help_label), { scope.launch { tip.show() } },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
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
    val turn by animateFloatAsState(if (isOpen) 180f else 0f, label = "chevron")
    Column {
        Row(
            Modifier.fillMaxWidth().clip(MaterialTheme.shapes.small).clickable(role = Role.Button, onClick = onToggle).heightIn(min = 48.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(title, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
            Icon(
                Icons.Rounded.ExpandMore,
                contentDescription = null,
                modifier = Modifier.rotate(turn),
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
        Text(title, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
        Text(value, style = MaterialTheme.typography.bodySmall.digits(), color = App.colors.secondary)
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
            Text(title, style = if (detail == null) MaterialTheme.typography.bodyMedium else MaterialTheme.typography.bodyMedium.weight(FontWeight.Medium))
            if (detail != null) Text(detail, style = MaterialTheme.typography.bodySmall, color = App.colors.secondary)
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
) = ElevatedCard(onClick, modifier.fillMaxWidth()) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(subtitle) },
        leadingContent = { Icon(icon, null, tint = MaterialTheme.colorScheme.primary) },
        trailingContent = { HelpTip(helpRes) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
    )
}

/** A page with its title and buttons at the top. The shell around it leaves room for the navigation. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PageScaffold(
    title: String,
    actions: @Composable RowScope.() -> Unit = {},
    bottomBar: @Composable () -> Unit = {},
    content: @Composable BoxScope.() -> Unit,
) = Scaffold(
    topBar = {
        TopAppBar({ Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() }) }, actions = actions)
    },
    bottomBar = bottomBar,
    contentWindowInsets = WindowInsets(0),
) { room -> Box(Modifier.padding(room).consumeWindowInsets(room).fillMaxSize()) { content() } }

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
