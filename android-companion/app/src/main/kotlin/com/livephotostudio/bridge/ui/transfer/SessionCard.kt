package com.livephotostudio.bridge.ui.transfer

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.HostMode
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.LanEndpoint
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.components.ActionButton
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.Segmented
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.weight
import kotlinx.coroutines.delay

/** The code this phone shows, the latest event, the link and Stop. */
@Composable
internal fun SessionCard(state: BridgeUiState, session: HostSessionInfo, onEvent: (BridgeUiEvent) -> Unit) {
    val colors = App.colors
    val isSending = session.mode == HostMode.SEND_MOTION_PHOTO
    AppCard(padding = 16.dp) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    stringResource(if (isSending) R.string.session_sending else R.string.session_receiving),
                    style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f),
                )
                if (session.endpoints.size == 1) {
                    Text(networkName(session.activeEndpoint), style = MaterialTheme.typography.bodySmall, color = colors.secondary)
                }
            }
            if (session.endpoints.size > 1) {
                Segmented(
                    session.endpoints.mapIndexed { index, one -> index to networkName(one) },
                    session.selectedEndpointIndex,
                    onSelect = { onEvent(BridgeUiEvent.SelectHostEndpoint(it)) },
                )
            }

            state.hostQrBitmap?.let { code ->
                Image(
                    code.asImageBitmap(),
                    stringResource(R.string.session_qr),
                    Modifier.shadow(3.dp, RoundedCornerShape(16.dp)).background(Color.White).padding(12.dp).size(220.dp),
                    filterQuality = FilterQuality.None,
                )
            }

            val status = when {
                session.lastUploadFailed -> stringResource(R.string.session_failed)
                session.transferCount == 0 ->
                    stringResource(if (isSending) R.string.session_wait_send else R.string.session_wait_receive)
                else -> stringResource(if (isSending) R.string.session_downloads else R.string.session_saved, session.transferCount)
            }
            val ink = when {
                session.lastUploadFailed -> colors.red
                session.transferCount == 0 -> colors.secondary
                else -> colors.green
            }
            val preview = state.hostPreview
            if (preview != null) {
                Row(
                    Modifier.fillMaxWidth().background(colors.well, RoundedCornerShape(12.dp)).padding(10.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Image(
                        preview.asImageBitmap(), null, Modifier.size(60.dp).clip(RoundedCornerShape(10.dp)),
                        contentScale = ContentScale.Crop,
                    )
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(
                            session.sharedFilename ?: stringResource(R.string.session_latest),
                            style = MaterialTheme.typography.bodyMedium.weight(FontWeight.SemiBold), maxLines = 1, overflow = TextOverflow.Ellipsis,
                        )
                        Text(status, style = MaterialTheme.typography.bodyMedium, color = ink)
                    }
                }
            } else {
                Text(status, style = MaterialTheme.typography.bodyMedium, color = ink, textAlign = TextAlign.Center)
            }

            LinkBox(session.shareUrl)
            ActionButton(
                stringResource(R.string.session_stop), { onEvent(BridgeUiEvent.StopHostSession) }, Modifier.fillMaxWidth(), color = colors.red,
            )
        }
    }
}

@Composable
private fun networkName(endpoint: LanEndpoint): String =
    stringResource(if (endpoint.isHotspot) R.string.network_hotspot else R.string.network_wifi, endpoint.ip)

@Composable
private fun LinkBox(link: String) {
    val clipboard = LocalClipboardManager.current
    var copies by remember(link) { mutableStateOf(0) }
    var isCopied by remember(link) { mutableStateOf(false) }
    LaunchedEffect(copies) {
        if (copies == 0) return@LaunchedEffect
        isCopied = true
        delay(2000)
        isCopied = false
    }
    Row(
        Modifier.fillMaxWidth().background(App.colors.well, RoundedCornerShape(10.dp)).padding(horizontal = 10.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            shortLink(link), style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
            color = App.colors.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
        )
        Box {
            ActionButton(
                stringResource(if (isCopied) R.string.session_copied else R.string.session_copy),
                onClick = {
                    clipboard.setText(AnnotatedString(link))
                    copies += 1
                },
            )
        }
    }
}

/** The address and the last letters. The middle is only a random code. */
private fun shortLink(link: String): String = if (link.length <= 36) link else "${link.take(27)}…${link.takeLast(7)}"
