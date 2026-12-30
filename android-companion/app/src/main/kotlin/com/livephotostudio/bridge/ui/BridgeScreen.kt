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
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.SwapHoriz
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.qr.QrScannerScreen
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.recent.PhotoCheckDialog
import com.livephotostudio.bridge.ui.recent.PhotoToolDialog
import com.livephotostudio.bridge.ui.recent.RecentPage
import com.livephotostudio.bridge.ui.studio.StudioPage
import com.livephotostudio.bridge.ui.studio.VideoSource
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.transfer.CallDialog
import com.livephotostudio.bridge.ui.transfer.SendWay
import com.livephotostudio.bridge.ui.transfer.TransferPage

/** Connects the pages with the system pickers, the scanner and the Gallery. */
@Composable
fun BridgeScreen(viewModel: BridgeViewModel) {
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val context = LocalContext.current

    LifecycleStartEffect(viewModel) {
        viewModel.onEvent(BridgeUiEvent.ScreenChanged(isVisible = true))
        onStopOrDispose { viewModel.onEvent(BridgeUiEvent.ScreenChanged(isVisible = false)) }
    }
    // Before the scanner, which replaces the pages.
    state.anywhereCall?.let { CallDialog(it, viewModel::onEvent) }
    LaunchedEffect(state.anywhereNews) {
        state.anywhereNews?.let {
            Toast.makeText(context, it, Toast.LENGTH_LONG).show()
            viewModel.onEvent(BridgeUiEvent.AnywhereNewsShown)
        }
    }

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
            when (sendWay) {
                SendWay.SHOW_CODE -> BridgeUiEvent.MediaPickedForHost(address)
                // Has a picker of its own, for several files.
                SendWay.ANYWHERE -> BridgeUiEvent.AnywhereSend(listOf(address))
                SendWay.SCAN, SendWay.LINK -> BridgeUiEvent.MediaPickedForSend(address, toLink = sendWay == SendWay.LINK)
            },
        )
    }

    val pickForAnywhere = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) viewModel.onEvent(BridgeUiEvent.AnywhereSend(uris.map { it.toString() }))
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
            when (way) {
                SendWay.ANYWHERE -> pickForAnywhere.launch(arrayOf("image/jpeg", "video/*"))
                SendWay.SHOW_CODE -> filePicker.launch(arrayOf("image/jpeg"))
                SendWay.SCAN, SendWay.LINK -> filePicker.launch(arrayOf("image/jpeg", "video/*"))
            }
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
    Section(BridgeTab.TRANSFER, R.string.nav_transfer, Icons.Rounded.SwapHoriz),
    Section(BridgeTab.RECENT, R.string.nav_recent, Icons.Rounded.History),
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
) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val isWide = maxWidth >= 700.dp
    val pages = rememberSaveableStateHolder()
    // Back returns to the first tab before it leaves the app.
    BackHandler(state.selectedTab != BridgeTab.STUDIO) { onEvent(BridgeUiEvent.SelectTab(BridgeTab.STUDIO)) }
    // Then it closes the video. While one is written it only leaves the app, and the work goes on.
    BackHandler(state.isEditingVideo && !state.isCreating) { onEvent(BridgeUiEvent.StudioClearVideo) }

    val page = @Composable {
        pages.SaveableStateProvider(state.selectedTab) {
            when (state.selectedTab) {
                BridgeTab.STUDIO -> StudioPage(state, onPickVideo, onPickVideos, onPickCollageVideo, onOpenInGallery, onEvent)
                BridgeTab.TRANSFER -> TransferPage(state, isWide, onPickFile, onOpenInGallery, onEvent)
                BridgeTab.RECENT -> RecentPage(
                    state.recentItems, canUseTools = !state.isCreating && !state.isBatchRunning && !state.isBatchSaving,
                    loadThumbnail, onOpenInGallery, onPickCover, onEvent,
                )
            }
        }
    }
    Scaffold(
        bottomBar = { if (!isWide && !state.isEditingVideo) TabBar(state, onEvent) },
        // The bar of each page leaves room for the status bar, and that of an open video for the lower edge.
        contentWindowInsets = if (!isWide && state.isEditingVideo && !state.isBatchOpen) {
            WindowInsets(0)
        } else {
            WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom)
        },
    ) { room ->
        Row(
            Modifier.fillMaxSize().padding(room).consumeWindowInsets(room)
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)),
        ) {
            if (isWide) SideList(state, onEvent)
            Box(Modifier.weight(1f).fillMaxHeight()) { page() }
        }
    }
}

@Composable
private fun TabBar(state: BridgeUiState, onEvent: (BridgeUiEvent) -> Unit) = NavigationBar {
    for (section in SECTIONS) {
        val isSelected = section.tab == state.selectedTab
        NavigationBarItem(
            selected = isSelected,
            onClick = { onEvent(BridgeUiEvent.SelectTab(section.tab)) },
            icon = { SectionIcon(section, state) },
            label = { Text(stringResource(section.title), maxLines = 1) },
        )
    }
}

@Composable
private fun SideList(state: BridgeUiState, onEvent: (BridgeUiEvent) -> Unit) = NavigationRail(
    header = {
        Icon(
            MovingPhotoIcon,
            contentDescription = stringResource(R.string.app_name),
            tint = App.colors.accent,
            modifier = Modifier.padding(vertical = 12.dp).size(28.dp),
        )
    },
) {
    for (section in SECTIONS) {
        val isSelected = section.tab == state.selectedTab
        NavigationRailItem(
            selected = isSelected,
            onClick = { onEvent(BridgeUiEvent.SelectTab(section.tab)) },
            icon = { SectionIcon(section, state) },
            label = { Text(stringResource(section.title), maxLines = 1) },
        )
    }
}

@Composable
private fun SectionIcon(section: Section, state: BridgeUiState) {
    val activeDesc = stringResource(R.string.nav_transfer_active)
    BadgedBox(
        badge = {
            if (section.tab == BridgeTab.TRANSFER && (state.hostSession != null || state.anywhere != null)) {
                Badge(
                    containerColor = App.colors.green,
                    modifier = Modifier.semantics { contentDescription = activeDesc },
                )
            } else if (section.tab == BridgeTab.RECENT && state.recentItems.isNotEmpty()) {
                Badge { Text("${state.recentItems.size}") }
            }
        },
    ) {
        Icon(section.icon, contentDescription = null)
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
