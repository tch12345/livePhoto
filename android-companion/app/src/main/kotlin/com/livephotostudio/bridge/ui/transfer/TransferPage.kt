package com.livephotostudio.bridge.ui.transfer

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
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
import com.livephotostudio.bridge.ui.components.ActionCard
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.components.NoticeRow
import com.livephotostudio.bridge.ui.components.PageHeader
import com.livephotostudio.bridge.ui.components.PillButton
import com.livephotostudio.bridge.ui.components.ReceiveIcon
import com.livephotostudio.bridge.ui.components.Segmented
import com.livephotostudio.bridge.ui.components.SendIcon
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.weight

/** What a picked file is for. */
enum class SendWay { SCAN, LINK, SHOW_CODE }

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
            way == SendWay.LINK -> onEvent(BridgeUiEvent.ManualSendClicked)
            else -> onEvent(BridgeUiEvent.MediaPickedForHost(file.uriString))
        }
    }
    val receive = { onEvent(BridgeUiEvent.OpenScanner(ScanPurpose.RECEIVE_MOTION_PHOTO)) }

    Column(Modifier.fillMaxSize().imePadding()) {
        if (isWide) PageHeader(stringResource(R.string.nav_transfer), true)
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            if (!isWide) PageHeader(stringResource(R.string.nav_transfer), false)
            Column(
                Modifier.widthIn(max = 756.dp).padding(horizontal = 18.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Segmented(
                    listOf(
                        TransferPeer.IPHONE to stringResource(R.string.peer_iphone),
                        TransferPeer.COMPUTER to stringResource(R.string.peer_computer),
                    ),
                    state.transferPeer,
                    onSelect = { onEvent(BridgeUiEvent.SelectTransferPeer(it)) },
                )
                val session = state.hostSession
                val notice = state.transferNotice
                when {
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
                        if (state.transferPeer == TransferPeer.IPHONE) {
                            IphoneCards(isWide, send, receive) { onEvent(BridgeUiEvent.StartHostReceive) }
                        } else {
                            ComputerCards(state.manualUrl, isWide, send, receive, onEvent)
                        }
                    }
                }
                if (notice?.savedUri != null && !state.isTransferring) {
                    PillButton(
                        stringResource(R.string.open_gallery), { onOpenInGallery(notice.savedUri) }, Modifier.fillMaxWidth(),
                        icon = Icons.Rounded.PhotoLibrary, height = 50.dp, textStyle = Type.body,
                    )
                }
            }
        }
    }
}

/** Two cards, side by side on a wide screen. */
@Composable
private fun CardPair(isWide: Boolean, first: @Composable (Modifier) -> Unit, second: @Composable (Modifier) -> Unit) {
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
    Text(text, style = Type.caption, color = App.colors.secondary, modifier = modifier)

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

@OptIn(ExperimentalLayoutApi::class)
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
        Hint(stringResource(R.string.link_prompt))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LinkField(link, { onEvent(BridgeUiEvent.ManualUrlChanged(it)) }, Modifier.weight(1f).widthIn(min = 150.dp))
            PillButton(
                stringResource(R.string.link_receive), { onEvent(BridgeUiEvent.ManualReceiveClicked) }, enabled = link.isNotBlank(),
            )
            PillButton(stringResource(R.string.link_send), { onSend(SendWay.LINK) }, enabled = link.isNotBlank())
        }
    }
}

@Composable
private fun LinkField(link: String, onChange: (String) -> Unit, modifier: Modifier) {
    val label = stringResource(R.string.link_prompt)
    BasicTextField(
        link,
        onChange,
        modifier.semantics { contentDescription = label },
        singleLine = true,
        textStyle = Type.subheadline.copy(color = App.colors.label),
        cursorBrush = SolidColor(App.colors.accent),
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Uri),
    ) { field ->
        Box(
            Modifier.heightIn(min = 44.dp).border(0.5.dp, App.colors.separator, RoundedCornerShape(8.dp)).padding(horizontal = 10.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (link.isEmpty()) {
                Text(
                    stringResource(R.string.link_example), style = Type.subheadline,
                    color = App.colors.secondary.copy(alpha = 0.3f), maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
            field()
        }
    }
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
                file.displayName, style = Type.subheadline.weight(FontWeight.SemiBold),
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            val kind = when {
                file.isVerifiedMotionPhoto -> R.string.file_motion
                file.isVideo -> R.string.file_video
                else -> R.string.file_still
            }
            Text(
                stringResource(kind, TransferProtocol.formatByteSize(file.sizeBytes)),
                style = Type.caption,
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
            CircularProgressIndicator({ progress }, Modifier.size(32.dp), App.colors.accent, 3.dp, App.colors.fill)
        } else {
            CircularProgressIndicator(Modifier.size(32.dp), App.colors.secondary, 3.dp)
        }
        Text(
            state.transferStatus ?: stringResource(R.string.status_working),
            style = Type.subheadline, color = App.colors.secondary, textAlign = TextAlign.Center,
        )
    }
}
