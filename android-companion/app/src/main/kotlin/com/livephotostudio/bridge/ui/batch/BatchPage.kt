package com.livephotostudio.bridge.ui.batch

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.BatchItem
import com.livephotostudio.bridge.domain.BatchItemState
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.media.MadePhoto
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.components.AppCard
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.MovingPhotoIcon
import com.livephotostudio.bridge.ui.components.PageHeader
import com.livephotostudio.bridge.ui.components.PillButton
import com.livephotostudio.bridge.ui.components.PillStyle
import com.livephotostudio.bridge.ui.components.RowOrStack
import com.livephotostudio.bridge.ui.components.SymbolButton
import com.livephotostudio.bridge.ui.studio.SwitchRow
import com.livephotostudio.bridge.ui.studio.verdictText
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type
import com.livephotostudio.bridge.ui.theme.digits
import com.livephotostudio.bridge.ui.theme.weight

/** Several videos, one after the other, each with the choices the Studio would start with. */
@Composable
internal fun BatchPage(state: BridgeUiState, isWide: Boolean, onAdd: () -> Unit, onEvent: (BridgeUiEvent) -> Unit) {
    val view = LocalView.current
    // Android slows an app down, or ends it, once the screen is off.
    DisposableEffect(view, state.isBatchRunning) {
        view.keepScreenOn = state.isBatchRunning
        onDispose { view.keepScreenOn = false }
    }
    val isBusy = state.isBatchRunning || state.isBatchSaving
    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        LazyColumn(
            Modifier.weight(1f).widthIn(max = 712.dp),
            contentPadding = PaddingValues(bottom = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item {
                PageHeader(stringResource(R.string.batch_title), isWide) {
                    SymbolButton(
                        Icons.Rounded.Close, stringResource(R.string.batch_close),
                        { onEvent(BridgeUiEvent.BatchClosed) }, color = App.colors.label, size = 22.dp,
                    )
                }
            }
            item {
                AppCard(Modifier.padding(horizontal = 16.dp)) {
                    val options = state.batchOptions
                    SwitchRow(R.string.sound_title, R.string.sound_help, options.removeSound, !isBusy) {
                        onEvent(BridgeUiEvent.BatchOptionsChanged(options.copy(removeSound = it)))
                    }
                    SwitchRow(R.string.info_title, R.string.info_help, options.keepInfo, !isBusy) {
                        onEvent(BridgeUiEvent.BatchOptionsChanged(options.copy(keepInfo = it)))
                    }
                }
            }
            items(state.batchItems, key = { it.id }) { item ->
                BatchRow(item, state.batchThumbs[item.id], canChange = !state.isBatchSaving, onEvent)
            }
        }
        BatchBar(state, isBusy, onAdd, onEvent)
    }
}

@Composable
private fun BatchRow(item: BatchItem<MadePhoto>, thumb: Bitmap?, canChange: Boolean, onEvent: (BridgeUiEvent) -> Unit) =
    AppCard(Modifier.padding(horizontal = 16.dp), padding = 10.dp) {
        val colors = App.colors
        var isAsking by remember { mutableStateOf(false) }
        val remove = { onEvent(BridgeUiEvent.BatchRemove(item.id)) }
        if (isAsking) ConfirmDialog(R.string.batch_remove_question, R.string.batch_remove, { isAsking = false }, remove)
        Row(verticalAlignment = Alignment.CenterVertically) {
            val shape = Modifier.size(48.dp).clip(RoundedCornerShape(9.dp))
            if (thumb != null) {
                Image(remember(thumb) { thumb.asImageBitmap() }, null, shape, contentScale = ContentScale.Crop)
            } else {
                Box(shape.background(colors.well), contentAlignment = Alignment.Center) {
                    Icon(MovingPhotoIcon, null, tint = colors.secondary, modifier = Modifier.size(22.dp))
                }
            }
            Column(Modifier.weight(1f).padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(item.name, style = Type.subheadline.weight(FontWeight.Medium), maxLines = 1, overflow = TextOverflow.Ellipsis)
                val (text, ink) = when (item.state) {
                    BatchItemState.WAITING -> stringResource(R.string.batch_waiting) to colors.secondary
                    BatchItemState.WORKING -> stringResource(R.string.batch_working) to colors.accent
                    BatchItemState.FAILED -> item.error.orEmpty() to colors.red
                    BatchItemState.DONE -> {
                        val verdict = item.verdict
                        val words = stringResource(verdictText(verdict))
                        val ground = if (verdict == MotionPassVerdict.PASS) colors.green else colors.orange
                        (if (item.isSaved) "${stringResource(R.string.result_title)} · $words" else words) to ground
                    }
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    val dotColor = when (item.state) {
                        BatchItemState.WAITING -> colors.secondary.copy(alpha = 0.5f)
                        BatchItemState.WORKING -> colors.accent
                        BatchItemState.FAILED -> colors.red
                        BatchItemState.DONE -> if (item.verdict == MotionPassVerdict.PASS) colors.green else colors.orange
                    }
                    Box(Modifier.size(7.dp).background(dotColor, CircleShape))
                    Text(text, style = Type.caption, color = ink, maxLines = 3, overflow = TextOverflow.Ellipsis)
                }
            }
            if (item.state == BatchItemState.FAILED) {
                SymbolButton(
                    Icons.Rounded.Refresh, stringResource(R.string.batch_retry), { onEvent(BridgeUiEvent.BatchRetry(item.id)) },
                    enabled = canChange,
                )
            }
            if (item.state != BatchItemState.WORKING) {
                SymbolButton(
                    Icons.Rounded.Edit, stringResource(R.string.batch_edit), { onEvent(BridgeUiEvent.StudioVideoPicked(item.uriString)) },
                )
                SymbolButton(
                    Icons.Rounded.Close, stringResource(R.string.batch_remove),
                    // A finished photo that was not saved yet would be lost.
                    { if (item.photo != null) isAsking = true else remove() },
                    color = colors.secondary, enabled = canChange,
                )
            }
        }
    }

@Composable
private fun BatchBar(state: BridgeUiState, isBusy: Boolean, onAdd: () -> Unit, onEvent: (BridgeUiEvent) -> Unit) = Box(
    Modifier.fillMaxWidth().background(App.colors.card),
    contentAlignment = Alignment.Center,
) {
    val waiting = state.batchItems.count { it.state == BatchItemState.WAITING }
    val finished = state.batchItems.count { it.state == BatchItemState.DONE || it.state == BatchItemState.FAILED }
    val hasUnsaved = state.batchItems.any { it.photo != null }
    var isAsking by remember { mutableStateOf(false) }
    if (isAsking) {
        ConfirmDialog(
            if (hasUnsaved) R.string.batch_clear_unsaved_question else R.string.batch_clear_question, R.string.batch_clear,
            { isAsking = false }, { onEvent(BridgeUiEvent.BatchClear) },
        )
    }
    Column(
        Modifier.widthIn(max = 680.dp).fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (state.isBatchRunning || finished > 0) {
            LinearProgressIndicator(
                progress = { finished.toFloat() / state.batchItems.size.coerceAtLeast(1) },
                modifier = Modifier.fillMaxWidth().clip(CircleShape),
            )
        }
        Row(Modifier.heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(batchSummary(state), style = Type.subheadline.digits().weight(FontWeight.SemiBold))
            HelpTip(R.string.batch_help)
            state.batchNotice?.let {
                Text(it, style = Type.caption, color = App.colors.secondary, modifier = Modifier.weight(1f))
            }
        }
        RowOrStack {
            PillButton(
                stringResource(R.string.batch_clear), { isAsking = true },
                enabled = !isBusy && state.batchItems.isNotEmpty(),
            )
            PillButton(stringResource(R.string.batch_add), onAdd, enabled = !state.isBatchSaving)
        }
        if (hasUnsaved && !state.isBatchRunning) {
            PillButton(
                stringResource(R.string.batch_save_all), { onEvent(BridgeUiEvent.BatchSaveAll) }, Modifier.fillMaxWidth(),
                style = if (waiting == 0) PillStyle.PRIMARY else PillStyle.GREY, enabled = !state.isBatchSaving && !state.isCreating,
            )
        }
        if (state.isBatchRunning) {
            PillButton(
                stringResource(if (state.isBatchStopping) R.string.batch_stopping else R.string.batch_stop),
                { onEvent(BridgeUiEvent.BatchStop) }, Modifier.fillMaxWidth(), height = 50.dp, enabled = !state.isBatchStopping,
            )
        } else if (waiting > 0) {
            PillButton(
                pluralStringResource(R.plurals.batch_convert_all, waiting, waiting), { onEvent(BridgeUiEvent.BatchRun) },
                Modifier.fillMaxWidth(), style = PillStyle.PRIMARY, height = 50.dp, textStyle = Type.headline,
                enabled = !state.isBatchSaving && !state.isCreating,
            )
        }
    }
}

@Composable
private fun ConfirmDialog(questionRes: Int, actionRes: Int, onDismiss: () -> Unit, onConfirm: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    text = { Text(stringResource(questionRes), style = Type.subheadline) },
    confirmButton = {
        TextButton(onClick = {
            onDismiss()
            onConfirm()
        }) { Text(stringResource(actionRes), color = App.colors.red) }
    },
    dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
)

@Composable
internal fun batchSummary(state: BridgeUiState): String =
    stringResource(R.string.batch_summary, state.batchItems.count { it.state == BatchItemState.DONE }, state.batchItems.size)
