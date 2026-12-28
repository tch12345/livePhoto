package com.livephotostudio.bridge.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.MotionPhotosOn
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.TransferSubTab
import com.livephotostudio.bridge.qr.QrScannerScreen
import com.livephotostudio.bridge.ui.components.HostTabContent
import com.livephotostudio.bridge.ui.components.ScanTabContent
import com.livephotostudio.bridge.ui.recent.RecentTabContent
import com.livephotostudio.bridge.ui.studio.StudioTabContent

private data class NavDestination(
    val tab: BridgeTab,
    val labelRes: Int,
    val icon: ImageVector,
)

private val NAV_DESTINATIONS = listOf(
    NavDestination(BridgeTab.STUDIO, R.string.nav_studio, Icons.Rounded.AutoAwesome),
    NavDestination(BridgeTab.TRANSFER, R.string.nav_transfer, Icons.Rounded.QrCodeScanner),
    NavDestination(BridgeTab.RECENT, R.string.nav_recent, Icons.Rounded.History),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BridgeScreen(viewModel: BridgeViewModel) {
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val context = LocalContext.current

    // OpenDocument returns unmodified raw media bytes (preserving Motion Photo MP4 trailers and full videos).
    val studioVideoPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            viewModel.onEvent(BridgeUiEvent.StudioVideoPicked(uri.toString()))
        }
    }

    val sendMediaPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            viewModel.onEvent(BridgeUiEvent.MediaPickedForSend(uri.toString()))
        }
    }

    val hostMotionPhotoPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            viewModel.onEvent(BridgeUiEvent.MediaPickedForHost(uri.toString()))
        }
    }

    // The collage video to replace, or 0 to add one. Kept while the picker is open.
    var collagePanel by rememberSaveable { mutableIntStateOf(0) }
    val collageVideoPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            viewModel.onEvent(BridgeUiEvent.StudioCollageVideoPicked(uri.toString(), collagePanel.takeIf { it > 0 }))
        }
    }
    val onPickCollageVideo: (Int?) -> Unit = { panel ->
        collagePanel = panel ?: 0
        collageVideoPicker.launch(arrayOf("video/*"))
    }

    val scanPurpose = state.activeScanPurpose
    if (scanPurpose != null) {
        QrScannerScreen(
            purpose = scanPurpose,
            onQrScanned = { text -> viewModel.onEvent(BridgeUiEvent.QrScanned(text)) },
            onDismiss = { viewModel.onEvent(BridgeUiEvent.CloseScanner) },
        )
        return
    }

    val onOpenInGallery: (String) -> Unit = { contentUri ->
        openMotionPhotoInGallery(context, contentUri)
    }

    val onLinkCopied: () -> Unit = {
        Toast.makeText(
            context,
            context.getString(R.string.link_copied),
            Toast.LENGTH_SHORT,
        ).show()
    }

    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val isExpanded = maxWidth >= 600.dp

        if (isExpanded) {
            // Adaptive Medium/Expanded layout for Android Tablets, Foldables, and Landscape screens.
            Row(modifier = Modifier.fillMaxSize()) {
                NavigationRail(
                    modifier = Modifier.fillMaxHeight(),
                    header = {
                        Surface(
                            color = MaterialTheme.colorScheme.primaryContainer,
                            shape = RoundedCornerShape(14.dp),
                            modifier = Modifier.padding(top = 8.dp, bottom = 12.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.MotionPhotosOn,
                                contentDescription = stringResource(R.string.app_name),
                                tint = MaterialTheme.colorScheme.onPrimaryContainer,
                                modifier = Modifier
                                    .padding(10.dp)
                                    .size(24.dp),
                            )
                        }
                    },
                ) {
                    NAV_DESTINATIONS.forEach { dest ->
                        NavigationRailItem(
                            selected = state.selectedTab == dest.tab,
                            onClick = { viewModel.onEvent(BridgeUiEvent.SelectTab(dest.tab)) },
                            icon = {
                                Icon(
                                    imageVector = dest.icon,
                                    contentDescription = stringResource(dest.labelRes),
                                )
                            },
                            label = { Text(text = stringResource(dest.labelRes)) },
                        )
                    }
                }

                Scaffold(
                    modifier = Modifier.weight(1f),
                    topBar = {
                        TopAppBar(
                            title = {
                                Text(
                                    text = stringResource(R.string.app_name),
                                    fontWeight = FontWeight.SemiBold,
                                )
                            },
                        )
                    },
                ) { innerPadding ->
                    MainTabHostContent(
                        state = state,
                        isExpanded = true,
                        viewModel = viewModel,
                        onPickStudioVideo = { studioVideoPicker.launch(arrayOf("video/*")) },
                        onPickCollageVideo = onPickCollageVideo,
                        onPickSendMedia = { sendMediaPicker.launch(arrayOf("image/jpeg", "video/*")) },
                        onPickHostMotionPhoto = { hostMotionPhotoPicker.launch(arrayOf("image/jpeg")) },
                        onOpenInGallery = onOpenInGallery,
                        onLinkCopied = onLinkCopied,
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(innerPadding),
                    )
                }
            }
        } else {
            // Adaptive Compact layout for Android Phones with Material 3 bottom NavigationBar.
            Scaffold(
                topBar = {
                    TopAppBar(
                        title = {
                            Text(
                                text = stringResource(R.string.app_name),
                                fontWeight = FontWeight.SemiBold,
                            )
                        },
                    )
                },
                bottomBar = {
                    NavigationBar {
                        NAV_DESTINATIONS.forEach { dest ->
                            NavigationBarItem(
                                selected = state.selectedTab == dest.tab,
                                onClick = { viewModel.onEvent(BridgeUiEvent.SelectTab(dest.tab)) },
                                icon = {
                                    Icon(
                                        imageVector = dest.icon,
                                        contentDescription = stringResource(dest.labelRes),
                                    )
                                },
                                label = { Text(text = stringResource(dest.labelRes)) },
                            )
                        }
                    }
                },
            ) { innerPadding ->
                MainTabHostContent(
                    state = state,
                    isExpanded = false,
                    viewModel = viewModel,
                    onPickStudioVideo = { studioVideoPicker.launch(arrayOf("video/*")) },
                    onPickCollageVideo = onPickCollageVideo,
                    onPickSendMedia = { sendMediaPicker.launch(arrayOf("image/jpeg", "video/*")) },
                    onPickHostMotionPhoto = { hostMotionPhotoPicker.launch(arrayOf("image/jpeg")) },
                    onOpenInGallery = onOpenInGallery,
                    onLinkCopied = onLinkCopied,
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(innerPadding),
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MainTabHostContent(
    state: BridgeUiState,
    isExpanded: Boolean,
    viewModel: BridgeViewModel,
    onPickStudioVideo: () -> Unit,
    onPickCollageVideo: (Int?) -> Unit,
    onPickSendMedia: () -> Unit,
    onPickHostMotionPhoto: () -> Unit,
    onOpenInGallery: (String) -> Unit,
    onLinkCopied: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val horizontalPad = if (isExpanded) 24.dp else 16.dp
    Column(
        modifier = modifier
            .verticalScroll(rememberScrollState())
            .padding(horizontal = horizontalPad, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (state.isBusy) {
            TransferProgressCard(
                label = state.busyLabel,
                progress = state.progress,
            )
        }

        state.banner?.let { banner ->
            StatusBannerCard(
                banner = banner,
                onDismiss = { viewModel.onEvent(BridgeUiEvent.DismissBanner) },
            )
        }

        when (state.selectedTab) {
            BridgeTab.STUDIO -> StudioTabContent(
                state = state,
                isExpanded = isExpanded,
                onPickVideo = onPickStudioVideo,
                onPickCollageVideo = onPickCollageVideo,
                onOpenInGallery = onOpenInGallery,
                onEvent = viewModel::onEvent,
            )

            BridgeTab.TRANSFER -> {
                if (isExpanded) {
                    // Side-by-side Scan + Host QR cards on Tablet / Landscape.
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        verticalAlignment = Alignment.Top,
                    ) {
                        ScanTabContent(
                            state = state,
                            onPickMedia = onPickSendMedia,
                            onEvent = viewModel::onEvent,
                            modifier = Modifier.weight(1f),
                        )
                        HostTabContent(
                            state = state,
                            onPickMotionPhotoToHost = onPickHostMotionPhoto,
                            onLinkCopied = onLinkCopied,
                            onEvent = viewModel::onEvent,
                            modifier = Modifier.weight(1f),
                        )
                    }
                } else {
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        SegmentedButton(
                            selected = state.transferSubTab == TransferSubTab.SCAN,
                            onClick = {
                                viewModel.onEvent(BridgeUiEvent.SelectTransferSubTab(TransferSubTab.SCAN))
                            },
                            shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                        ) {
                            Text(text = stringResource(R.string.tab_scan))
                        }
                        SegmentedButton(
                            selected = state.transferSubTab == TransferSubTab.HOST,
                            onClick = {
                                viewModel.onEvent(BridgeUiEvent.SelectTransferSubTab(TransferSubTab.HOST))
                            },
                            shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                        ) {
                            Text(text = stringResource(R.string.tab_host))
                        }
                    }

                    when (state.transferSubTab) {
                        TransferSubTab.SCAN -> ScanTabContent(
                            state = state,
                            onPickMedia = onPickSendMedia,
                            onEvent = viewModel::onEvent,
                        )

                        TransferSubTab.HOST -> HostTabContent(
                            state = state,
                            onPickMotionPhotoToHost = onPickHostMotionPhoto,
                            onLinkCopied = onLinkCopied,
                            onEvent = viewModel::onEvent,
                        )
                    }
                }
            }

            BridgeTab.RECENT -> RecentTabContent(
                items = state.recentItems,
                isBusy = state.isBusy,
                isExpanded = isExpanded,
                loadThumbnail = viewModel::loadRecentThumbnail,
                onOpenInGallery = onOpenInGallery,
                onEvent = viewModel::onEvent,
            )
        }
    }
}

private fun openMotionPhotoInGallery(context: Context, contentUri: String) {
    val launched = runCatching {
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(Uri.parse(contentUri), "image/jpeg")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
        true
    }.getOrDefault(false)

    if (!launched) {
        Toast.makeText(
            context,
            context.getString(R.string.error_open_gallery),
            Toast.LENGTH_SHORT,
        ).show()
    }
}

@Composable
private fun TransferProgressCard(
    label: String?,
    progress: Float?,
) {
    Surface(
        color = MaterialTheme.colorScheme.primaryContainer,
        shape = RoundedCornerShape(16.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.padding(16.dp)) {
            if (!label.isNullOrBlank()) {
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onPrimaryContainer,
                )
                Spacer(modifier = Modifier.height(10.dp))
            }
            if (progress != null) {
                LinearProgressIndicator(
                    progress = { progress.coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

@Composable
private fun StatusBannerCard(
    banner: BridgeBanner,
    onDismiss: () -> Unit,
) {
    val isError = banner is BridgeBanner.Error
    val containerColor = if (isError) {
        MaterialTheme.colorScheme.errorContainer
    } else {
        MaterialTheme.colorScheme.secondaryContainer
    }
    val contentColor = if (isError) {
        MaterialTheme.colorScheme.onErrorContainer
    } else {
        MaterialTheme.colorScheme.onSecondaryContainer
    }
    val text = when (banner) {
        is BridgeBanner.Success -> banner.message
        is BridgeBanner.Error -> banner.message
    }

    Surface(
        color = containerColor,
        shape = RoundedCornerShape(16.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(start = 14.dp, top = 10.dp, bottom = 10.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = if (isError) Icons.Rounded.Warning else Icons.Rounded.CheckCircle,
                contentDescription = null,
                tint = contentColor,
                modifier = Modifier.size(20.dp),
            )
            Spacer(modifier = Modifier.width(10.dp))
            Text(
                text = text,
                style = MaterialTheme.typography.bodyMedium,
                color = contentColor,
                modifier = Modifier.weight(1f),
            )
            IconButton(onClick = onDismiss) {
                Icon(
                    imageVector = Icons.Rounded.Close,
                    contentDescription = stringResource(R.string.status_dismiss),
                    tint = contentColor,
                    modifier = Modifier.size(18.dp),
                )
            }
        }
    }
}
