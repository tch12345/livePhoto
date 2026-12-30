package com.livephotostudio.bridge.ui.recent

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeUiState
import com.livephotostudio.bridge.ui.components.HelpTip
import com.livephotostudio.bridge.ui.components.NoticeRow
import com.livephotostudio.bridge.ui.studio.ChecksCard
import com.livephotostudio.bridge.ui.studio.verdictColor
import com.livephotostudio.bridge.ui.studio.verdictIcon
import com.livephotostudio.bridge.ui.studio.verdictText
import com.livephotostudio.bridge.ui.theme.App

/** Tells whether a finished moving photo would also move on the iPhone Lock Screen. */
@Composable
internal fun PhotoCheckDialog(state: BridgeUiState, onChoose: () -> Unit, onEvent: (BridgeUiEvent) -> Unit) = AlertDialog(
    onDismissRequest = { onEvent(BridgeUiEvent.ClosePhotoCheck) },
    containerColor = App.colors.page,
    title = {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.photo_check_title), style = MaterialTheme.typography.titleMedium)
            HelpTip(R.string.photo_check_help)
        }
    },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            val check = state.photoCheck
            when {
                state.isCheckingPhoto -> Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(color = App.colors.accent)
                }
                check != null -> {
                    val verdict = check.report.verdict
                    NoticeRow(verdictIcon(verdict), verdictColor(verdict), stringResource(verdictText(verdict)))
                    ChecksCard(
                        check.report, check.video, check.plan, check.motion, fix = null,
                        keepsOriginal = true, enabled = false, onFix = null,
                    )
                }
                else -> Text(state.photoCheckError ?: stringResource(R.string.photo_check_hint), style = MaterialTheme.typography.bodyMedium)
            }
        }
    },
    confirmButton = {
        TextButton(onClick = onChoose, enabled = !state.isCheckingPhoto) { Text(stringResource(R.string.photo_check_choose), color = App.colors.accent) }
    },
    dismissButton = {
        TextButton(onClick = { onEvent(BridgeUiEvent.ClosePhotoCheck) }) { Text(stringResource(R.string.photo_check_close)) }
    },
)
