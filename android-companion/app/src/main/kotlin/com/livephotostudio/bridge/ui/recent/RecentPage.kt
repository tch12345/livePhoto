package com.livephotostudio.bridge.ui.recent

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Gif
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.PermMedia
import androidx.compose.material.icons.rounded.Photo
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.Verified
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.RecentItemSource
import com.livephotostudio.bridge.domain.formatSecondsMs
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.PhotoTool
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.components.PageHeader
import com.livephotostudio.bridge.ui.components.PillButton
import com.livephotostudio.bridge.ui.components.PillStyle
import com.livephotostudio.bridge.ui.components.RowOrStack
import com.livephotostudio.bridge.ui.components.SendIcon
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight
import java.text.DateFormat
import java.util.Date

@Composable
internal fun RecentPage(
    items: List<RecentHistoryItem>,
    /** Off while the Studio is writing a video. */
    canUseTools: Boolean,
    isWide: Boolean,
    loadThumbnail: suspend (RecentHistoryItem) -> Bitmap?,
    onOpenInGallery: (String) -> Unit,
    onPickCover: (RecentHistoryItem) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    var isClearing by remember { mutableStateOf(false) }
    val header = @Composable {
        PageHeader(
            stringResource(R.string.nav_recent),
            isWide,
            actions = {
                SymbolButton(Icons.Rounded.Verified, stringResource(R.string.photo_check_title), { onEvent(BridgeUiEvent.OpenPhotoCheck) })
                if (items.isNotEmpty()) {
                    Box(
                        Modifier.heightIn(min = 44.dp).clickable { isClearing = true }.padding(horizontal = 12.dp),
                        contentAlignment = Alignment.Center,
                    ) { Text(stringResource(R.string.recent_clear), style = Type.body.weight(FontWeight.Medium), color = App.colors.red) }
                }
            },
        )
    }
    if (items.isEmpty()) {
        EmptyRecent(header, onEvent)
    } else {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item { header() }
            item {
                Text(
                    stringResource(R.string.recent_count, items.size),
                    style = Type.subheadline.weight(FontWeight.SemiBold),
                    color = App.colors.secondary,
                    modifier = Modifier.padding(start = 36.dp, top = 6.dp, bottom = 8.dp),
                )
            }
            itemsIndexed(items, key = { _, item -> item.id }) { index, item ->
                val top = if (index == 0) 26.dp else 0.dp
                val bottom = if (index == items.lastIndex) 26.dp else 0.dp
                Box(
                    Modifier.padding(horizontal = 16.dp)
                        .clip(RoundedCornerShape(topStart = top, topEnd = top, bottomStart = bottom, bottomEnd = bottom)),
                ) {
                    RecentRow(item, isLast = index == items.lastIndex, canUseTools, loadThumbnail, onOpenInGallery, onPickCover, onEvent)
                }
            }
        }
    }
    if (isClearing) ClearDialog({ isClearing = false }) { onEvent(BridgeUiEvent.ClearRecent) }
}

@Composable
private fun ClearDialog(onDismiss: () -> Unit, onClear: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(stringResource(R.string.recent_clear_title), style = Type.headline) },
    text = { Text(stringResource(R.string.recent_clear_message), style = Type.subheadline) },
    confirmButton = {
        TextButton(onClick = {
            onDismiss()
            onClear()
        }) { Text(stringResource(R.string.recent_clear), color = App.colors.red) }
    },
    dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
)

/** Tap to open in the Gallery, swipe left to delete. */
@Composable
private fun RecentRow(
    item: RecentHistoryItem,
    isLast: Boolean,
    canUseTools: Boolean,
    loadThumbnail: suspend (RecentHistoryItem) -> Bitmap?,
    onOpenInGallery: (String) -> Unit,
    onPickCover: (RecentHistoryItem) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    val delete = { onEvent(BridgeUiEvent.DeleteRecentItem(item.id)) }
    val deleteText = stringResource(R.string.recent_delete)
    val swipe = rememberSwipeToDismissBoxState(
        confirmValueChange = { value ->
            if (value == SwipeToDismissBoxValue.EndToStart) delete()
            value == SwipeToDismissBoxValue.EndToStart
        },
    )
    SwipeToDismissBox(
        swipe,
        backgroundContent = {
            Box(Modifier.fillMaxSize().background(App.colors.red).padding(end = 20.dp), contentAlignment = Alignment.CenterEnd) {
                Text(deleteText, style = Type.subheadline, color = Color.White)
            }
        },
        enableDismissFromStartToEnd = false,
    ) {
        Column(Modifier.background(App.colors.card)) {
            Row(
                Modifier.fillMaxWidth().clickable { onOpenInGallery(item.contentUri) }
                    .semantics { customActions = listOf(CustomAccessibilityAction(deleteText) { delete(); true }) }
                    .padding(start = 20.dp, end = 8.dp, top = 18.dp, bottom = 18.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Thumbnail(item, loadThumbnail)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) { Facts(item) }
                MoreButton(item, canUseTools, onPickCover, onEvent)
            }
            if (!isLast) {
                Box(Modifier.padding(start = 90.dp, end = 20.dp).fillMaxWidth().height(0.5.dp).background(App.colors.separator))
            }
        }
    }
}

@Composable
private fun Facts(item: RecentHistoryItem) {
    val locale = LocalConfiguration.current.locales[0]
    val date = remember(item.createdAtEpochMs, locale) {
        DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT, locale).format(Date(item.createdAtEpochMs))
    }
    val isStudio = item.source == RecentItemSource.STUDIO_CREATED
    Text(
        item.filename.substringBeforeLast('.'), style = Type.subheadline.weight(FontWeight.Medium), maxLines = 1, overflow = TextOverflow.Ellipsis,
    )
    val source = stringResource(if (isStudio) R.string.recent_source_studio else R.string.recent_source_received)
    Text("$source · $date", style = Type.caption, color = App.colors.secondary)
    val facts = listOfNotNull(
        if (item.width > 0 && item.height > 0) "${item.width}×${item.height}" else null,
        if (item.durationMs > 0) formatSecondsMs(item.durationMs) else null,
    )
    if (facts.isNotEmpty()) Text(facts.joinToString(" · "), style = Type.caption.digits(), color = App.colors.secondary)

    // Only a problem needs a label.
    val problem = when {
        isStudio && item.passVerdict == MotionPassVerdict.FAIL -> R.string.recent_not_iphone
        !item.hasSamsungSeft -> R.string.recent_not_samsung
        else -> null
    }
    if (problem != null) {
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Icon(Icons.Rounded.Warning, null, tint = App.colors.orange, modifier = Modifier.size(16.dp))
            Text(stringResource(problem), style = Type.caption, color = App.colors.orange)
        }
    }
}

private val TOOLS = listOf(
    Triple(PhotoTool.FILES, R.string.tools_files, Icons.Rounded.PermMedia),
    Triple(PhotoTool.GIF, R.string.tools_gif, Icons.Rounded.Gif),
    Triple(PhotoTool.FRAMES, R.string.tools_frames, Icons.Rounded.PhotoLibrary),
    Triple(PhotoTool.COVER, R.string.tools_cover, Icons.Rounded.Photo),
)

/** To the iPhone app by scanning its code, or to any browser with a code shown here. Then what else can be made of it. */
@Composable
private fun MoreButton(
    item: RecentHistoryItem,
    canUseTools: Boolean,
    onPickCover: (RecentHistoryItem) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    var isOpen by remember { mutableStateOf(false) }
    Box {
        SymbolButton(Icons.Rounded.MoreHoriz, stringResource(R.string.recent_more_a11y, item.filename), { isOpen = true })
        DropdownMenu(
            isOpen, { isOpen = false }, shape = RoundedCornerShape(14.dp), containerColor = App.colors.card,
        ) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.card_send_iphone), style = Type.body) },
                onClick = {
                    isOpen = false
                    onEvent(BridgeUiEvent.ScanSendExistingMotionPhoto(item.localCopyPath, item.contentUri))
                },
                leadingIcon = { Icon(SendIcon, null) },
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.card_show_send), style = Type.body) },
                onClick = {
                    isOpen = false
                    onEvent(BridgeUiEvent.HostExistingMotionPhoto(item.localCopyPath, item.contentUri))
                },
                leadingIcon = { Icon(Icons.Rounded.QrCode, null) },
            )
            HorizontalDivider(color = App.colors.separator)
            for ((tool, title, icon) in TOOLS) {
                DropdownMenuItem(
                    text = { Text(stringResource(title), style = Type.body) },
                    onClick = {
                        isOpen = false
                        if (tool == PhotoTool.COVER) onPickCover(item) else onEvent(BridgeUiEvent.PhotoToolStarted(item, tool))
                    },
                    leadingIcon = { Icon(icon, null) },
                    enabled = canUseTools,
                )
            }
        }
    }
}

@Composable
private fun Thumbnail(item: RecentHistoryItem, load: suspend (RecentHistoryItem) -> Bitmap?) {
    val picture by produceState<Bitmap?>(null, item.id) { value = load(item) }
    val shape = Modifier.size(58.dp).clip(RoundedCornerShape(11.dp))
    val shown = picture
    if (shown != null) {
        Image(shown.asImageBitmap(), null, shape, contentScale = ContentScale.Crop)
    } else {
        Box(shape.background(App.colors.well), contentAlignment = Alignment.Center) {
            Icon(MovingPhotoIcon, null, tint = App.colors.secondary, modifier = Modifier.size(24.dp))
        }
    }
}

@Composable
private fun EmptyRecent(header: @Composable () -> Unit, onEvent: (BridgeUiEvent) -> Unit) =
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        header()
        Column(
            Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 90.dp, bottom = 40.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            Icon(Icons.Rounded.History, null, tint = App.colors.secondary, modifier = Modifier.size(52.dp))
            Column(
                Modifier.widthIn(max = 420.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(stringResource(R.string.recent_empty_title), style = Type.title3, textAlign = TextAlign.Center)
                Text(
                    stringResource(R.string.recent_empty_text),
                    style = Type.subheadline, color = App.colors.secondary, textAlign = TextAlign.Center,
                )
            }
            RowOrStack(Modifier.widthIn(max = 320.dp), spacing = 12.dp) {
                PillButton(
                    stringResource(R.string.recent_open_studio), { onEvent(BridgeUiEvent.SelectTab(BridgeTab.STUDIO)) },
                    style = PillStyle.PRIMARY, textStyle = Type.body,
                )
                PillButton(
                    stringResource(R.string.nav_transfer), { onEvent(BridgeUiEvent.SelectTab(BridgeTab.TRANSFER)) },
                    textStyle = Type.body,
                )
            }
        }
    }
