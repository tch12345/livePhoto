package com.livephotostudio.bridge.ui.transfer

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.ui.AnywhereCall
import com.livephotostudio.bridge.ui.AnywhereStep
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.components.ActionButton
import com.livephotostudio.bridge.ui.components.ActionCard
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.AppSwitch
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.SendIcon
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.core.P2pDevice

/** Send or receive with a device on any network. */
@Composable
internal fun AnywhereCards(isWide: Boolean, devices: List<P2pDevice>, onSend: () -> Unit, onEvent: (BridgeUiEvent) -> Unit) =
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        val sendTo = { id: String? ->
            onEvent(BridgeUiEvent.AnywhereSendTo(id))
            onSend()
        }
        if (devices.isNotEmpty()) DevicesCard(devices, sendTo, onEvent)
        CardPair(
            isWide,
            { ActionCard(SendIcon, stringResource(R.string.anywhere_send), stringResource(R.string.anywhere_send_line), R.string.anywhere_help, { sendTo(null) }, it) },
            {
                ActionCard(
                    Icons.Rounded.QrCodeScanner, stringResource(R.string.anywhere_receive), stringResource(R.string.anywhere_receive_line),
                    R.string.anywhere_receive_help, { onEvent(BridgeUiEvent.OpenScanner(ScanPurpose.RECEIVE_ANYWHERE)) }, it,
                )
            },
        )
        AppCard(spacing = 8.dp) {
            var code by rememberSaveable { mutableStateOf("") }
            OutlinedTextField(
                code,
                { code = it },
                Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.anywhere_paste), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false),
            )
            ActionButton(
                stringResource(R.string.link_receive), { onEvent(BridgeUiEvent.AnywhereReceive(code)) }, enabled = code.isNotBlank(),
            )
        }
    }

/** Remembered devices need no code. */
@Composable
private fun DevicesCard(devices: List<P2pDevice>, onSendTo: (String) -> Unit, onEvent: (BridgeUiEvent) -> Unit) = AppCard {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(stringResource(R.string.anywhere_devices), style = MaterialTheme.typography.titleSmall)
        HelpTip(R.string.anywhere_devices_help)
    }
    devices.forEach { device ->
        val sendTo = stringResource(R.string.anywhere_send_to, device.name)
        val forget = "${stringResource(R.string.anywhere_forget)}: ${device.name}"
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(
                device.name, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            TextButton({ onSendTo(device.id) }, Modifier.semantics { contentDescription = sendTo }) {
                Text(stringResource(R.string.anywhere_send))
            }
            IconButton({ onEvent(BridgeUiEvent.AnywhereForget(device.id)) }) {
                Icon(Icons.Rounded.Close, forget, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        val always = stringResource(R.string.anywhere_always)
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(always, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            AppSwitch(device.acceptsAll, { onEvent(BridgeUiEvent.AnywhereAcceptsAll(device.id, it)) }, "$always: ${device.name}")
        }
    }
}

/** The code, the six digits or the progress. */
@Composable
internal fun AnywhereSession(step: AnywhereStep, onEvent: (BridgeUiEvent) -> Unit) {
    val view = LocalView.current
    // Android slows an app down, or ends it, once the screen is off.
    DisposableEffect(view) {
        view.keepScreenOn = true
        onDispose { view.keepScreenOn = false }
    }
    AppCard(padding = 16.dp) {
        Column(
            Modifier.fillMaxWidth(),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            when (step) {
                AnywhereStep.Preparing -> {
                    CircularProgressIndicator(Modifier.size(32.dp))
                    Line(stringResource(R.string.status_working))
                }
                is AnywhereStep.Code -> CodeToScan(step)
                is AnywhereStep.WaitingFor -> {
                    CircularProgressIndicator(Modifier.size(32.dp))
                    Line(stringResource(R.string.anywhere_wait_receiver, step.device))
                }
                is AnywhereStep.WaitingForAccept -> {
                    CircularProgressIndicator(Modifier.size(32.dp))
                    Line(stringResource(R.string.anywhere_wait_accept, step.device))
                }
                is AnywhereStep.Compare -> {
                    Line(stringResource(R.string.anywhere_compare, step.device))
                    Digits(step.digits)
                    var remembers by rememberSaveable { mutableStateOf(false) }
                    val remember = stringResource(R.string.anywhere_remember)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(remember, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                        AppSwitch(remembers, { remembers = it }, remember)
                    }
                    ActionButton(
                        stringResource(R.string.anywhere_allow), { onEvent(BridgeUiEvent.AnywhereAnswer(true, remembers)) }, Modifier.fillMaxWidth(),
                        isMain = true,
                    )
                }
                is AnywhereStep.Waiting -> {
                    Line(stringResource(R.string.anywhere_waiting))
                    Digits(step.digits)
                }
                is AnywhereStep.Moving -> Movement(step)
            }
            if (step is AnywhereStep.Compare) {
                ActionButton(
                    stringResource(R.string.anywhere_decline), { onEvent(BridgeUiEvent.AnywhereAnswer(false)) }, Modifier.fillMaxWidth(),
                    color = App.colors.red,
                )
            } else {
                ActionButton(
                    stringResource(R.string.session_stop), { onEvent(BridgeUiEvent.AnywhereStop) }, Modifier.fillMaxWidth(),
                    color = App.colors.red,
                )
            }
        }
    }
}

@Composable
private fun CodeToScan(step: AnywhereStep.Code) {
    val clipboard = LocalClipboardManager.current
    var isCopied by remember(step.ticket) { mutableStateOf(false) }
    Line(stringResource(R.string.anywhere_scan_this))
    step.picture?.let { code ->
        Image(
            code.asImageBitmap(),
            stringResource(R.string.session_qr),
            Modifier.background(Color.White, RoundedCornerShape(16.dp)).padding(12.dp).size(236.dp),
            filterQuality = FilterQuality.None,
        )
    }
    ActionButton(
        stringResource(if (isCopied) R.string.session_copied else R.string.anywhere_copy),
        {
            clipboard.setText(AnnotatedString(step.ticket))
            isCopied = true
        },
    )
}

@Composable
private fun Line(text: String) = Text(text, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)

@Composable
private fun Digits(digits: String) =
    Text(digits, style = MaterialTheme.typography.displaySmall.copy(fontFamily = FontFamily.Monospace), maxLines = 1)

@Composable
private fun Movement(step: AnywhereStep.Moving) {
    LinearProgressIndicator({ step.share }, Modifier.fillMaxWidth())
    val text = stringResource(if (step.isRelayed) R.string.anywhere_relayed else R.string.anywhere_direct, (step.share * 100).toInt())
    Line(if (step.count > 1) stringResource(R.string.anywhere_item_of, step.item, step.count, text) else text)
}

/** A remembered device wants to send something. It lies above every page. */
@Composable
internal fun CallDialog(call: AnywhereCall, onEvent: (BridgeUiEvent) -> Unit) {
    var always by rememberSaveable { mutableStateOf(false) }
    val question = call as? AnywhereCall.Question
    AlertDialog(
        // A touch beside the dialog is not an answer.
        onDismissRequest = {},
        containerColor = App.colors.page,
        title = { Text(stringResource(R.string.anywhere_receive), style = MaterialTheme.typography.titleMedium) },
        text = {
            Column(
                Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                when (call) {
                    is AnywhereCall.Digits -> {
                        Line(stringResource(R.string.anywhere_waiting))
                        Digits(call.digits)
                    }
                    is AnywhereCall.Question -> {
                        Line(
                            if (call.count > 1) {
                                stringResource(R.string.anywhere_incoming_many, call.device, call.count)
                            } else {
                                stringResource(R.string.anywhere_incoming, call.device, call.title)
                            },
                        )
                        val label = stringResource(R.string.anywhere_always)
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                            AppSwitch(always, { always = it }, label)
                        }
                    }
                    AnywhereCall.Working -> CircularProgressIndicator(Modifier.size(32.dp))
                    is AnywhereCall.Moving -> Movement(call.step)
                }
            }
        },
        confirmButton = {
            if (question != null) {
                TextButton({ onEvent(BridgeUiEvent.AnywhereCallAnswer(true, always)) }) { Text(stringResource(R.string.anywhere_accept)) }
            }
        },
        dismissButton = {
            if (question != null) {
                TextButton({ onEvent(BridgeUiEvent.AnywhereCallAnswer(false)) }) { Text(stringResource(R.string.anywhere_refuse)) }
            } else {
                TextButton({ onEvent(BridgeUiEvent.AnywhereCallStop) }) { Text(stringResource(R.string.session_stop)) }
            }
        },
    )
}
