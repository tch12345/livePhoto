package com.livephotostudio.bridge.ui

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.SwapHorizontalCircle
import androidx.compose.material.icons.rounded.WatchLater
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.qr.QrScannerScreen
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.components.shrinkToFit
import com.livephotostudio.bridge.ui.recent.PhotoCheckDialog
import com.livephotostudio.bridge.ui.recent.PhotoToolDialog
import com.livephotostudio.bridge.ui.recent.RecentPage
import com.livephotostudio.bridge.ui.studio.StudioPage
import com.livephotostudio.bridge.ui.studio.VideoSource
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.weight
import com.livephotostudio.bridge.ui.transfer.SendWay
import com.livephotostudio.bridge.ui.transfer.TransferPage

/** Connects the pages with the system pickers, the scanner and the Gallery. */
@Composable
fun BridgeScreen(viewModel: BridgeViewModel) {
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val context = LocalContext.current

    val scanPurpose = state.activeScanPurpose
    if (scanPurpose != null) {
        BackHandler { viewModel.onEvent(BridgeUiEvent.CloseScanner) }
    }

    val pickVideo = rememberVideoPicker { viewModel.onEvent(BridgeUiEvent.StudioVideoPicked(it)) }
    val pickCollageVideo = rememberVideoPicker { viewModel.onEvent(BridgeUiEvent.StudioCollageVideoPicked(it)) }

    val pickVideos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { uris ->
        viewModel.onEvent(BridgeUiEvent.BatchVideosPicked(uris.map { it.toString() }))
    }

    // OpenDocument returns the unchanged bytes, so the video inside a Motion Photo is kept.
    var sendWay by rememberSaveable { mutableStateOf(SendWay.SCAN) }
    val filePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val address = uri?.toString() ?: return@rememberLauncherForActivityResult
        viewModel.onEvent(
            if (sendWay == SendWay.SHOW_CODE) {
                BridgeUiEvent.MediaPickedForHost(address)
            } else {
                BridgeUiEvent.MediaPickedForSend(address, toLink = sendWay == SendWay.LINK)
            },
        )
    }

    val pickPhotoToCheck = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) viewModel.onEvent(BridgeUiEvent.PhotoPickedForCheck(uri.toString()))
    }

    var coverItemId by rememberSaveable { mutableStateOf("") }
    val coverPicker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) viewModel.onEvent(BridgeUiEvent.CoverPicked(coverItemId, uri.toString()))
    }
    val pickCover = { item: RecentHistoryItem ->
        coverItemId = item.id
        coverPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
    }

    if (scanPurpose != null) {
        QrScannerScreen(
            purpose = scanPurpose,
            onQrScanned = { text -> viewModel.onEvent(BridgeUiEvent.QrScanned(text)) },
            onDismiss = { viewModel.onEvent(BridgeUiEvent.CloseScanner) },
        )
        return
    }

    BridgeShell(
        state = state,
        loadThumbnail = viewModel::loadRecentThumbnail,
        onPickVideo = pickVideo,
        onPickVideos = { pickVideos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly)) },
        onPickCollageVideo = pickCollageVideo,
        onPickFile = { way ->
            sendWay = way
            filePicker.launch(if (way == SendWay.SHOW_CODE) arrayOf("image/jpeg") else arrayOf("image/jpeg", "video/*"))
        },
        onOpenInGallery = { openInGallery(context, it) },
        onPickCover = pickCover,
        onEvent = viewModel::onEvent,
    )
    state.photoTool?.let { tool ->
        PhotoToolDialog(tool, { pickCover(tool.item) }, { shareFiles(context, it) }, viewModel::onEvent)
    }
    if (state.isCheckOpen) PhotoCheckDialog(state, { pickPhotoToCheck.launch(arrayOf("image/jpeg")) }, viewModel::onEvent)
}

/** The system's photo picker or its file picker. */
@Composable
private fun rememberVideoPicker(onPicked: (String) -> Unit): (VideoSource) -> Unit {
    val gallery = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) onPicked(uri.toString())
    }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) onPicked(uri.toString())
    }
    return { source ->
        when (source) {
            VideoSource.GALLERY -> gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly))
            VideoSource.FILES -> files.launch(arrayOf("video/*"))
        }
    }
}

private class Section(val tab: BridgeTab, val title: Int, val icon: ImageVector)

private val SECTIONS = listOf(
    Section(BridgeTab.STUDIO, R.string.nav_studio, MovingPhotoIcon),
    Section(BridgeTab.TRANSFER, R.string.nav_transfer, Icons.Rounded.SwapHorizontalCircle),
    Section(BridgeTab.RECENT, R.string.nav_recent, Icons.Rounded.WatchLater),
)

/** The three pages with the tab bar below them, or a list beside them on a wide screen. */
@Composable
internal fun BridgeShell(
    state: BridgeUiState,
    loadThumbnail: suspend (RecentHistoryItem) -> Bitmap?,
    onPickVideo: (VideoSource) -> Unit,
    onPickVideos: () -> Unit,
    onPickCollageVideo: (VideoSource) -> Unit,
    onPickFile: (SendWay) -> Unit,
    onOpenInGallery: (String) -> Unit,
    onPickCover: (RecentHistoryItem) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) = BoxWithConstraints(Modifier.fillMaxSize().background(App.colors.page)) {
    val isWide = maxWidth >= 700.dp
    val pages = rememberSaveableStateHolder()
    // Back returns to the first tab before it leaves the app.
    BackHandler(state.selectedTab != BridgeTab.STUDIO) { onEvent(BridgeUiEvent.SelectTab(BridgeTab.STUDIO)) }

    val page = @Composable {
        pages.SaveableStateProvider(state.selectedTab) {
            when (state.selectedTab) {
                BridgeTab.STUDIO -> StudioPage(state, isWide, onPickVideo, onPickVideos, onPickCollageVideo, onOpenInGallery, onEvent)
                BridgeTab.TRANSFER -> TransferPage(state, isWide, onPickFile, onOpenInGallery, onEvent)
                BridgeTab.RECENT -> RecentPage(
                    state.recentItems, canUseTools = !state.isCreating && !state.isBatchRunning && !state.isBatchSaving,
                    isWide, loadThumbnail, onOpenInGallery, onPickCover, onEvent,
                )
            }
        }
    }
    if (isWide) {
        Row(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing)) {
            SideList(state, onEvent)
            Box(Modifier.weight(1f).fillMaxHeight()) { page() }
        }
    } else {
        Column(Modifier.fillMaxSize()) {
            Box(
                Modifier.weight(1f).windowInsetsPadding(
                    WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal),
                ),
            ) { page() }
            TabBar(state.selectedTab, onEvent)
        }
    }
}

@Composable
private fun TabBar(selected: BridgeTab, onEvent: (BridgeUiEvent) -> Unit) = Column(Modifier.background(App.colors.card)) {
    Box(Modifier.fillMaxWidth().height(0.5.dp).background(App.colors.separator))
    Row(Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.navigationBars).selectableGroup()) {
        for (section in SECTIONS) {
            val isSelected = section.tab == selected
            val ink = if (isSelected) App.colors.accent else App.colors.secondary
            Column(
                Modifier.weight(1f).heightIn(min = 50.dp).selectable(
                    selected = isSelected,
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Tab,
                    onClick = { onEvent(BridgeUiEvent.SelectTab(section.tab)) },
                ).padding(horizontal = 4.dp, vertical = 5.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Icon(section.icon, null, tint = ink, modifier = Modifier.size(25.dp))
                Text(
                    stringResource(section.title), style = Type.caption2.weight(FontWeight.Medium), color = ink,
                    maxLines = 1, softWrap = false, modifier = Modifier.shrinkToFit(),
                )
            }
        }
    }
}

@Composable
private fun SideList(state: BridgeUiState, onEvent: (BridgeUiEvent) -> Unit) = Column(
    Modifier.width(228.dp).fillMaxHeight().padding(horizontal = 10.dp).selectableGroup(),
) {
    Box(Modifier.heightIn(min = 76.dp).padding(start = 6.dp), contentAlignment = Alignment.CenterStart) {
        Text(stringResource(R.string.app_name), style = Type.headline.weight(FontWeight.Bold))
    }
    for (section in SECTIONS) {
        val isSelected = section.tab == state.selectedTab
        Row(
            Modifier.fillMaxWidth().heightIn(min = 46.dp).clip(RoundedCornerShape(8.dp))
                .background(if (isSelected) App.colors.fill else App.colors.page)
                .selectable(isSelected, role = Role.Tab) { onEvent(BridgeUiEvent.SelectTab(section.tab)) }
                .padding(horizontal = 9.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val ink = if (isSelected) App.colors.accent else App.colors.label
            Icon(section.icon, null, tint = App.colors.accent, modifier = Modifier.size(20.dp))
            Text(stringResource(section.title), style = Type.body, color = ink, modifier = Modifier.weight(1f))
            if (section.tab == BridgeTab.TRANSFER && state.hostSession != null) {
                val active = stringResource(R.string.nav_transfer_active)
                Box(Modifier.size(8.dp).background(App.colors.green, CircleShape).semantics { contentDescription = active })
            } else if (section.tab == BridgeTab.RECENT && state.recentItems.isNotEmpty()) {
                Text(
                    "${state.recentItems.size}",
                    style = Type.caption2.weight(FontWeight.SemiBold),
                    color = App.colors.secondary,
                    modifier = Modifier.background(App.colors.fill, CircleShape).padding(horizontal = 7.dp, vertical = 2.dp),
                )
            }
        }
    }
}

/** Opens the share sheet of the system for files that were just saved. */
private fun shareFiles(context: Context, files: List<SavedMedia>) {
    val addresses = ArrayList(files.map { Uri.parse(it.uriString) })
    val types = files.map { if (it.displayName.endsWith(".gif")) "image/gif" else if (it.displayName.endsWith(".jpg")) "image/jpeg" else "video/*" }
    val intent = Intent(if (addresses.size == 1) Intent.ACTION_SEND else Intent.ACTION_SEND_MULTIPLE).apply {
        type = types.distinct().singleOrNull() ?: "*/*"
        if (addresses.size == 1) {
            putExtra(Intent.EXTRA_STREAM, addresses[0])
        } else {
            putParcelableArrayListExtra(Intent.EXTRA_STREAM, addresses)
        }
        // The share sheet reads the files with the rights in the clip.
        clipData = ClipData.newRawUri(null, addresses[0]).also { clip -> addresses.drop(1).forEach { clip.addItem(ClipData.Item(it)) } }
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    context.startActivity(Intent.createChooser(intent, null))
}

private fun openInGallery(context: Context, contentUri: String) {
    val intent = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(Uri.parse(contentUri), "image/jpeg")
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    if (runCatching { context.startActivity(intent) }.isFailure) {
        Toast.makeText(context, R.string.error_open_gallery, Toast.LENGTH_SHORT).show()
    }
}
