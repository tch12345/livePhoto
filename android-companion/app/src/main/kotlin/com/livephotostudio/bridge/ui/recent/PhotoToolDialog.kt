package com.livephotostudio.bridge.ui.recent

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.PhotoTool
import com.livephotostudio.bridge.ui.PhotoToolState
import com.livephotostudio.bridge.ui.theme.App
import com.livephotostudio.bridge.ui.theme.Type

/** A tool at work on a finished photo, then what it saved. A new cover is shown here before it is saved. */
@Composable
internal fun PhotoToolDialog(
    state: PhotoToolState,
    onPickCover: () -> Unit,
    onShare: (List<SavedMedia>) -> Unit,
    onEvent: (BridgeUiEvent) -> Unit,
) {
    val close = { onEvent(BridgeUiEvent.PhotoToolClosed) }
    val asksForCover = state.tool == PhotoTool.COVER && !state.isWorking && !state.isDone
    // Files kept by a very old Android have no address that other apps may open.
    val canShare = state.saved.isNotEmpty() && state.saved.all { it.uriString.startsWith("content:") }
    AlertDialog(
        // A touch beside the dialog must not stop the work.
        onDismissRequest = { if (!state.isWorking) close() },
        containerColor = App.colors.page,
        title = {
            Text(
                when {
                    state.isWorking -> stringResource(R.string.tools_working)
                    state.error != null || !state.isDone -> stringResource(title(state.tool)).removeSuffix("…")
                    state.tool == PhotoTool.FILES -> stringResource(R.string.tools_done_files)
                    state.tool == PhotoTool.GIF -> stringResource(R.string.tools_done_gif)
                    state.tool == PhotoTool.FRAMES -> pluralStringResource(R.plurals.tools_done_frames, state.saved.size, state.saved.size)
                    else -> stringResource(R.string.tools_done_cover)
                },
                style = Type.headline,
            )
        },
        text = {
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                state.coverPreview?.let {
                    Image(it.asImageBitmap(), null, Modifier.heightIn(max = 300.dp).clip(RoundedCornerShape(14.dp)))
                }
                if (state.tool == PhotoTool.COVER && !state.isDone) {
                    Text(stringResource(R.string.tools_cover_note), style = Type.subheadline, color = App.colors.secondary)
                }
                state.error?.let { Text(it, style = Type.subheadline, color = App.colors.red) }
                state.saved.firstOrNull()?.let { Text(it.relativePath, style = Type.subheadline, color = App.colors.secondary) }
                if (state.isWorking) {
                    val progress = state.progress
                    if (progress == null) {
                        LinearProgressIndicator(Modifier.fillMaxWidth(), color = App.colors.accent, trackColor = App.colors.fill)
                    } else {
                        LinearProgressIndicator(
                            progress = { progress }, Modifier.fillMaxWidth(), color = App.colors.accent, trackColor = App.colors.fill,
                            drawStopIndicator = {},
                        )
                    }
                }
                if (asksForCover) {
                    TextButton(onPickCover) { Text(stringResource(R.string.tools_cover_picker), color = App.colors.accent) }
                }
            }
        },
        confirmButton = {
            when {
                asksForCover && state.coverPreview != null -> TextButton({ onEvent(BridgeUiEvent.CoverSaved) }) {
                    Text(stringResource(R.string.tools_cover_save), color = App.colors.accent)
                }
                canShare -> TextButton({ onShare(state.saved) }) {
                    Text(stringResource(R.string.tools_share), color = App.colors.accent)
                }
            }
        },
        dismissButton = {
            TextButton(close) { Text(stringResource(if (state.isWorking || asksForCover) R.string.cancel else R.string.tools_close)) }
        },
    )
}

private fun title(tool: PhotoTool): Int = when (tool) {
    PhotoTool.FILES -> R.string.tools_files
    PhotoTool.GIF -> R.string.tools_gif
    PhotoTool.FRAMES -> R.string.tools_frames
    PhotoTool.COVER -> R.string.tools_cover
}
