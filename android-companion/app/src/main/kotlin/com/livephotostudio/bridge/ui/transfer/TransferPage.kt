package com.livephotostudio.bridge.ui.transfer

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Cancel
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.IosShare
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.PickedMedia
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.domain.TransferPeer
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.components.ActionButton
import com.livephotostudio.bridge.ui.components.ActionCard
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.components.NoticeRow
import com.livephotostudio.bridge.ui.components.PageScaffold
import com.livephotostudio.bridge.ui.components.ReceiveIcon
import com.livephotostudio.bridge.ui.components.RowOrStack
import com.livephotostudio.bridge.ui.components.Segmented
import com.livephotostudio.bridge.ui.components.SendIcon
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.weight

/** What a picked file is for. */
enum class SendWay { SCAN, LINK, SHOW_CODE, ANYWHERE }

/**
 * Transfers with an iPhone or a computer. Scanning the other device's code works between the apps; a code shown here is
 * for any browser.
 */
@Composable
internal fun TransferPage(
    state: BridgeUiState,
    isWide: Boolean,
    onPickFile: (SendWay) -> Unit,
    onOpenInGallery: (String) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    // A file that was shared into the app, or picked before, does not have to be picked again.
    val send: (SendWay) -> Unit = { way ->
        val file = state.selectedMedia
        when {
            file == null || (way == SendWay.SHOW_CODE && !file.isVerifiedMotionPhoto) -> onPickFile(way)
            way == SendWay.SCAN -> onEvent(BridgeUiEvent.OpenScanner(ScanPurpose.SEND_MEDIA))
            way == SendWay.ANYWHERE -> onEvent(BridgeUiEvent.AnywhereSend())
            way == SendWay.LINK -> onEvent(BridgeUiEvent.ManualSendClicked)
            else -> onEvent(BridgeUiEvent.MediaPickedForHost(file.uriString))
        }
    }
    val receive = { onEvent(BridgeUiEvent.OpenScanner(ScanPurpose.RECEIVE_MOTION_PHOTO)) }

    PageScaffold(stringResource(R.string.nav_transfer)) {
        Column(
            Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(
                Modifier.widthIn(max = 756.dp).padding(horizontal = 18.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Segmented(
                    listOf(
                        TransferPeer.IPHONE to stringResource(R.string.peer_iphone),
                        TransferPeer.COMPUTER to stringResource(R.string.peer_computer),
                        TransferPeer.ANYWHERE to stringResource(R.string.peer_anywhere),
                    ),
                    state.transferPeer,
                    onSelect = { onEvent(BridgeUiEvent.SelectTransferPeer(it)) },
                )
                val session = state.hostSession
                val anywhere = state.anywhere
                val notice = state.transferNotice
                when {
                    anywhere != null -> AnywhereSession(anywhere, onEvent)
                    session != null -> SessionCard(state, session, onEvent)
                    state.isTransferring -> BusyCard(state)
                    else -> {
                        if (notice != null) {
                            AppCard {
                                NoticeRow(
                                    if (notice.isError) Icons.Rounded.Warning else Icons.Rounded.CheckCircle,
                                    if (notice.isError) App.colors.red else App.colors.green,
                                    notice.message,
                                )
                            }
                        }
                        state.selectedMedia?.let { FileCard(it) { onEvent(BridgeUiEvent.ForgetSelectedMedia) } }
                        when (state.transferPeer) {
                            TransferPeer.IPHONE -> IphoneCards(isWide, send, receive) { onEvent(BridgeUiEvent.StartHostReceive) }
                            TransferPeer.COMPUTER -> ComputerCards(state.manualUrl, isWide, send, receive, onEvent)
                            TransferPeer.ANYWHERE -> AnywhereCards(isWide, state.rememberedDevices, { send(SendWay.ANYWHERE) }, onEvent)
                        }
                    }
                }
                if (notice?.savedUri != null && !state.isTransferring && anywhere == null) {
                    ActionButton(
                        stringResource(R.string.open_gallery), { onOpenInGallery(notice.savedUri) }, Modifier.fillMaxWidth(),
                        icon = Icons.Rounded.PhotoLibrary,
                    )
                }
            }
        }
    }
}

/** Two cards, side by side on a wide screen. */
@Composable
internal fun CardPair(isWide: Boolean, first: @Composable (Modifier) -> Unit, second: @Composable (Modifier) -> Unit) {
    if (isWide) {
        Row(Modifier.height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            first(Modifier.weight(1f).fillMaxHeight())
            second(Modifier.weight(1f).fillMaxHeight())
        }
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            first(Modifier)
            second(Modifier)
        }
    }
}

@Composable
private fun Hint(text: String, modifier: Modifier = Modifier) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = App.colors.secondary, modifier = modifier)

@Composable
private fun WifiTip() = Row(
    Modifier.padding(horizontal = 4.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Icon(Icons.Rounded.Wifi, null, tint = App.colors.secondary, modifier = Modifier.size(16.dp))
    Hint(stringResource(R.string.wifi_tip))
}

@Composable
private fun IphoneCards(isWide: Boolean, onSend: (SendWay) -> Unit, onReceive: () -> Unit, onShowReceive: () -> Unit) =
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        CardPair(
            isWide,
            { ActionCard(SendIcon, stringResource(R.string.card_send_iphone), stringResource(R.string.card_send_iphone_text), R.string.card_send_iphone_help, { onSend(SendWay.SCAN) }, it) },
            { ActionCard(ReceiveIcon, stringResource(R.string.card_receive_iphone), stringResource(R.string.card_receive_iphone_text), R.string.card_receive_iphone_help, onReceive, it) },
        )
        WifiTip()
        BrowserCards(isWide, onSend, onShowReceive)
    }

/** A code on this screen works with every device that has a browser. */
@Composable
private fun BrowserCards(isWide: Boolean, onSend: (SendWay) -> Unit, onShowReceive: () -> Unit) {
    Hint(stringResource(R.string.browser_prompt), Modifier.padding(start = 4.dp, top = 6.dp))
    CardPair(
        isWide,
        { ActionCard(SendIcon, stringResource(R.string.card_show_send), stringResource(R.string.card_show_send_text), R.string.card_show_send_help, { onSend(SendWay.SHOW_CODE) }, it) },
        { ActionCard(ReceiveIcon, stringResource(R.string.card_show_receive), stringResource(R.string.card_show_receive_text), R.string.card_show_receive_help, onShowReceive, it) },
    )
}

@Composable
private fun ComputerCards(
    link: String,
    isWide: Boolean,
    onSend: (SendWay) -> Unit,
    onReceive: () -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
    CardPair(
        isWide,
        { ActionCard(Icons.Rounded.QrCodeScanner, stringResource(R.string.card_receive_pc), stringResource(R.string.card_receive_pc_text), R.string.card_receive_pc_help, onReceive, it) },
        { ActionCard(Icons.Rounded.IosShare, stringResource(R.string.card_send_pc), stringResource(R.string.card_send_pc_text), R.string.card_send_pc_help, { onSend(SendWay.SCAN) }, it) },
    )
    AppCard(spacing = 8.dp) {
        LinkField(link, { onEvent(BridgeUiEvent.ManualUrlChanged(it)) }, Modifier.fillMaxWidth())
        RowOrStack {
            ActionButton(stringResource(R.string.link_receive), { onEvent(BridgeUiEvent.ManualReceiveClicked) }, enabled = link.isNotBlank())
            ActionButton(stringResource(R.string.link_send), { onSend(SendWay.LINK) }, enabled = link.isNotBlank())
        }
    }
}

@Composable
private fun LinkField(link: String, onChange: (String) -> Unit, modifier: Modifier) {
    OutlinedTextField(
        link,
        onChange,
        modifier,
        label = { Text(stringResource(R.string.link_prompt), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        placeholder = { Text(stringResource(R.string.link_example), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Uri),
    )
}

/** The file that will be sent. */
@Composable
private fun FileCard(file: PickedMedia, onForget: () -> Unit) = AppCard(padding = 10.dp) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(
            if (file.isVideo) Icons.Rounded.Movie else MovingPhotoIcon, null,
            tint = App.colors.secondary, modifier = Modifier.padding(start = 6.dp).size(24.dp),
        )
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                file.displayName, style = MaterialTheme.typography.bodyMedium.weight(FontWeight.SemiBold),
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            val kind = when {
                file.isVerifiedMotionPhoto -> R.string.file_motion
                file.isVideo -> R.string.file_video
                else -> R.string.file_still
            }
            Text(
                stringResource(kind, TransferProtocol.formatByteSize(file.sizeBytes)),
                style = MaterialTheme.typography.bodySmall,
                color = if (kind == R.string.file_still) App.colors.orange else App.colors.secondary,
            )
        }
        SymbolButton(Icons.Outlined.Cancel, stringResource(R.string.file_forget), onForget, color = App.colors.secondary)
    }
}

@Composable
private fun BusyCard(state: BridgeUiState) = AppCard(padding = 24.dp) {
    Column(
        Modifier.fillMaxWidth(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        val progress = state.transferProgress
        if (progress != null && progress > 0f) {
            CircularProgressIndicator({ progress }, Modifier.size(32.dp))
        } else {
            CircularProgressIndicator(Modifier.size(32.dp))
        }
        Text(
            state.transferStatus ?: stringResource(R.string.status_working),
            style = MaterialTheme.typography.bodyMedium, color = App.colors.secondary, textAlign = TextAlign.Center,
        )
    }
}
