package com.livephotostudio.bridge.ui

import android.graphics.Bitmap
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.PickedMedia
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.domain.ScanPurpose

/**
 * Typed UI status/error banner model (rendered via localized Android string resources).
 */
sealed class BridgeBanner {
    data class Success(val message: String) : BridgeBanner()
    data class Error(val message: String) : BridgeBanner()
}

/**
 * Single immutable UDF state rendered by [BridgeScreen].
 */
data class BridgeUiState(
    val selectedTab: BridgeTab = BridgeTab.SCAN,
    val activeScanPurpose: ScanPurpose? = null,
    val selectedMedia: PickedMedia? = null,
    val manualUrl: String = "",
    val isBusy: Boolean = false,
    val busyLabel: String? = null,
    val progress: Float? = null,
    val banner: BridgeBanner? = null,
    val lastSavedMedia: SavedMedia? = null,
    val hostSession: HostSessionInfo? = null,
    val hostQrBitmap: Bitmap? = null,
)

/**
 * Unidirectional UI events dispatched from Composables and Activity to [BridgeViewModel].
 */
sealed class BridgeUiEvent {
    data class SelectTab(val tab: BridgeTab) : BridgeUiEvent()
    data class OpenScanner(val purpose: ScanPurpose) : BridgeUiEvent()
    data object CloseScanner : BridgeUiEvent()
    data class QrScanned(val rawContent: String) : BridgeUiEvent()
    data class MediaPickedForSend(val uriString: String, val fromShareSheet: Boolean = false) : BridgeUiEvent()
    data class MediaPickedForHost(val uriString: String) : BridgeUiEvent()
    data class ManualUrlChanged(val value: String) : BridgeUiEvent()
    data object ManualReceiveClicked : BridgeUiEvent()
    data object ManualSendClicked : BridgeUiEvent()
    data object StartHostReceive : BridgeUiEvent()
    data class SelectHostEndpoint(val index: Int) : BridgeUiEvent()
    data object StopHostSession : BridgeUiEvent()
    data object DismissBanner : BridgeUiEvent()
}
