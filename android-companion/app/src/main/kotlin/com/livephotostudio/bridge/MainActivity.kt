package com.livephotostudio.bridge

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import com.livephotostudio.bridge.ui.BridgeScreen
import com.livephotostudio.bridge.ui.BridgeUiEvent
import com.livephotostudio.bridge.ui.BridgeViewModel
import com.livephotostudio.bridge.ui.theme.LivePhotoBridgeTheme

/**
 * Entry point handling both normal launcher startup and incoming Android Share Sheet intents
 * (`Intent.ACTION_SEND` for videos into Studio and JPEG Motion Photos into Transfer).
 */
class MainActivity : ComponentActivity() {

    private val viewModel: BridgeViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // After a rotation the same intent comes again, and would open the shared file once more.
        if (savedInstanceState == null) handleIncomingIntent(intent)

        setContent {
            LivePhotoBridgeTheme {
                BridgeScreen(viewModel = viewModel)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        if (intent?.action != Intent.ACTION_SEND) return
        val streamUri = extractStreamUri(intent) ?: return
        viewModel.onEvent(
            BridgeUiEvent.IncomingSharedMedia(
                uriString = streamUri.toString(),
                mimeTypeHint = intent.type,
            ),
        )
    }

    @Suppress("DEPRECATION")
    private fun extractStreamUri(intent: Intent): Uri? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }
}
