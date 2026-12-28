package com.livephotostudio.bridge.ui

import android.graphics.Bitmap
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.PickedMedia
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.domain.StudioCreatedResult
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferSubTab
import com.livephotostudio.bridge.media.PreviewClip

/**
 * Typed UI status/error banner model (rendered via localized Android string resources).
 */
sealed class BridgeBanner {
    data class Success(val message: String) : BridgeBanner()
    data class Error(val message: String) : BridgeBanner()
}

/** Frames for one playback of the preview, the main video first. A new [id] starts it from the beginning. */
data class StudioPlayback(val id: Int, val clips: List<PreviewClip>)

/**
 * Single immutable UDF state rendered by [BridgeScreen].
 */
data class BridgeUiState(
    val selectedTab: BridgeTab = BridgeTab.STUDIO,
    val transferSubTab: TransferSubTab = TransferSubTab.SCAN,
    // Studio state
    val studioVideo: StudioVideoInfo? = null,
    val studioPlan: StudioTrimPlan? = null,
    val studioCoverPreview: Bitmap? = null,
    val isLoadingPreview: Boolean = false,
    val studioCreatedResult: StudioCreatedResult? = null,
    val studioEdit: ClipEdit = ClipEdit(),
    /** The collage video that the size and position controls change. */
    val studioPanel: Int = 0,
    /** Still pictures of the added collage videos, by address. */
    val studioCollageStills: Map<String, Bitmap> = emptyMap(),
    val studioPlayback: StudioPlayback? = null,
    val isLoadingPlayback: Boolean = false,
    val studioLoop: Boolean = false,
    // Transfer state (Scan + Host QR)
    val activeScanPurpose: ScanPurpose? = null,
    val selectedMedia: PickedMedia? = null,
    val manualUrl: String = "",
    val lastSavedMedia: SavedMedia? = null,
    val hostSession: HostSessionInfo? = null,
    val hostQrBitmap: Bitmap? = null,
    // Recent history state
    val recentItems: List<RecentHistoryItem> = emptyList(),
    // Shared busy / banner state
    val isBusy: Boolean = false,
    val busyLabel: String? = null,
    val progress: Float? = null,
    val banner: BridgeBanner? = null,
)

/**
 * Unidirectional UI events dispatched from Composables and Activity to [BridgeViewModel].
 */
sealed class BridgeUiEvent {
    data class SelectTab(val tab: BridgeTab) : BridgeUiEvent()
    data class SelectTransferSubTab(val subTab: TransferSubTab) : BridgeUiEvent()

    // Share Sheet intake
    data class IncomingSharedMedia(
        val uriString: String,
        val mimeTypeHint: String? = null,
    ) : BridgeUiEvent()

    // Standalone Studio events
    data class StudioVideoPicked(val uriString: String) : BridgeUiEvent()
    data class StudioStartChanged(val startMs: Long) : BridgeUiEvent()
    data class StudioDurationChanged(val clipDurationMs: Long) : BridgeUiEvent()
    data class StudioKeyframeChanged(val keyframeMs: Long) : BridgeUiEvent()
    data class StudioDurationAndKeyframeChanged(
        val clipDurationMs: Long,
        val keyframeMs: Long,
    ) : BridgeUiEvent()
    /** [replay] shows a changed motion at once. */
    data class StudioEditChanged(val edit: ClipEdit, val replay: Boolean = false) : BridgeUiEvent()
    /** A finger moved the picture by a share of its panel, and two fingers changed its size. */
    data class StudioPictureMoved(val x: Double, val y: Double, val zoom: Double) : BridgeUiEvent()
    data class StudioPanelSelected(val panel: Int) : BridgeUiEvent()
    /** [panel] is the video to replace, or null to add one. */
    data class StudioCollageVideoPicked(val uriString: String, val panel: Int?) : BridgeUiEvent()
    data class StudioCollageVideoRemoved(val panel: Int) : BridgeUiEvent()
    data object StudioPlayClicked : BridgeUiEvent()
    data class StudioPlaybackEnded(val id: Int) : BridgeUiEvent()
    data object StudioLoopClicked : BridgeUiEvent()
    data object StudioApplyRecommended : BridgeUiEvent()
    data object StudioCreateMotionPhoto : BridgeUiEvent()
    data object StudioClearVideo : BridgeUiEvent()

    // Transfer events (Scan + Host)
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

    // Cross-tab actions (from Studio result or Recent history)
    data class HostExistingMotionPhoto(
        val localCopyPath: String?,
        val contentUri: String,
    ) : BridgeUiEvent()

    data class ScanSendExistingMotionPhoto(
        val localCopyPath: String?,
        val contentUri: String,
    ) : BridgeUiEvent()

    data class DeleteRecentItem(val id: String) : BridgeUiEvent()
    data object DismissBanner : BridgeUiEvent()
}
