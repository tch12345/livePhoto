package com.livephotostudio.bridge.ui

import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.qr.QrScannerScreen
import com.livephotostudio.bridge.ui.components.HostTabContent
import com.livephotostudio.bridge.ui.components.ScanTabContent

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BridgeScreen(viewModel: BridgeViewModel) {
    val state by viewModel.uiState.collectAsStateWithLifecycle()
    val context = LocalContext.current

    // Use OpenDocument so Android returns the raw unmodified JPEG bytes (preserving appended MP4!).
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

    val scanPurpose = state.activeScanPurpose
    if (scanPurpose != null) {
        QrScannerScreen(
            purpose = scanPurpose,
            onQrScanned = { text -> viewModel.onEvent(BridgeUiEvent.QrScanned(text)) },
            onDismiss = { viewModel.onEvent(BridgeUiEvent.CloseScanner) },
        )
        return
    }

    val selectedTabIndex = if (state.selectedTab == BridgeTab.SCAN) 0 else 1

    Scaffold(
        topBar = {
            Column {
                TopAppBar(
                    title = {
                        Text(
                            text = stringResource(R.string.app_name),
                            fontWeight = FontWeight.SemiBold,
                        )
                    },
                )
                PrimaryTabRow(selectedTabIndex = selectedTabIndex) {
                    Tab(
                        selected = state.selectedTab == BridgeTab.SCAN,
                        onClick = { viewModel.onEvent(BridgeUiEvent.SelectTab(BridgeTab.SCAN)) },
                        text = { Text(stringResource(R.string.tab_scan)) },
                    )
                    Tab(
                        selected = state.selectedTab == BridgeTab.HOST,
                        onClick = { viewModel.onEvent(BridgeUiEvent.SelectTab(BridgeTab.HOST)) },
                        text = { Text(stringResource(R.string.tab_host)) },
                    )
                }
            }
        },
    ) { innerPadding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 16.dp),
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
                BridgeTab.SCAN -> ScanTabContent(
                    state = state,
                    onPickMedia = { sendMediaPicker.launch(arrayOf("image/jpeg", "video/*")) },
                    onEvent = viewModel::onEvent,
                )

                BridgeTab.HOST -> HostTabContent(
                    state = state,
                    onPickMotionPhotoToHost = { hostMotionPhotoPicker.launch(arrayOf("image/jpeg")) },
                    onLinkCopied = {
                        Toast.makeText(
                            context,
                            context.getString(R.string.link_copied),
                            Toast.LENGTH_SHORT,
                        ).show()
                    },
                    onEvent = viewModel::onEvent,
                )
            }
        }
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
