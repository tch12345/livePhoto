package com.livephotostudio.bridge.ui

import android.graphics.Bitmap
import com.livephotostudio.bridge.domain.BatchItem
import com.livephotostudio.bridge.domain.BatchOptions
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.LockScreen
import com.livephotostudio.bridge.domain.PhotoCheck
import com.livephotostudio.bridge.domain.PickedMedia
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.domain.StudioCreatedResult
import com.livephotostudio.bridge.domain.StudioPreviewMode
import com.livephotostudio.bridge.domain.StudioReadiness
import com.livephotostudio.bridge.domain.StudioTool
import com.livephotostudio.bridge.domain.StudioTrimDefaults
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferPeer
import com.livephotostudio.bridge.domain.evaluateStudioReadiness
import com.livephotostudio.bridge.domain.isSmallVideo
import com.livephotostudio.bridge.domain.length
import com.livephotostudio.bridge.domain.needsEncoding
import com.livephotostudio.bridge.media.MadePhoto
import com.livephotostudio.bridge.media.PreviewClip
import com.livephotostudio.core.FrameMotion
import com.livephotostudio.core.P2pDevice
import com.livephotostudio.core.Playback
import com.livephotostudio.core.TrimClip
import com.livephotostudio.core.TrimFeel
import com.livephotostudio.core.TrimPart
import com.livephotostudio.core.TrimRange
import com.livephotostudio.core.leadInShare
import com.livephotostudio.core.timedClip
import com.livephotostudio.core.trimFeel
import com.livephotostudio.core.wakeWindowSec

/** How the last transfer ended. [savedUri] is the photo that arrived. */
data class TransferNotice(val message: String, val isError: Boolean, val savedUri: String? = null)

/** A transfer over any network that is under way. */
sealed interface AnywhereStep {
    data object Preparing : AnywhereStep

    /** The other device needs this code. */
    data class Code(val ticket: String, val picture: Bitmap?) : AnywhereStep

    /** A remembered device is called, which needs the app open there. */
    data class WaitingFor(val device: String) : AnywhereStep

    /** Somebody has to accept it there. */
    data class WaitingForAccept(val device: String) : AnywhereStep

    /** The sender decides whether both screens show the same digits. */
    data class Compare(val device: String, val digits: String) : AnywhereStep
    data class Waiting(val digits: String) : AnywhereStep
    data class Moving(val share: Float, val item: Int, val count: Int, val isRelayed: Boolean) : AnywhereStep
}

/** A remembered device wants to send something to this one. */
sealed interface AnywhereCall {
    data class Digits(val digits: String) : AnywhereCall
    data class Question(val device: String, val title: String, val count: Int) : AnywhereCall
    data object Working : AnywhereCall
    data class Moving(val step: AnywhereStep.Moving) : AnywhereCall
}

/** Frames for one playback of the preview, the main video first. A new [id] starts it from the beginning. */
data class StudioPlayback(val id: Int, val clips: List<PreviewClip>)

/** What can be done with a finished photo in Recent. */
enum class PhotoTool { FILES, GIF, FRAMES, COVER }

/** One tool at work on [item], or what came of it. A new cover is shown before it is saved. */
data class PhotoToolState(
    val item: RecentHistoryItem,
    val tool: PhotoTool,
    val isWorking: Boolean = true,
    /** null while it is not known. */
    val progress: Float? = null,
    val cover: String? = null,
    val coverPreview: Bitmap? = null,
    val saved: List<SavedMedia> = emptyList(),
    val isDone: Boolean = false,
    val error: String? = null,
)

/**
 * Single immutable UDF state rendered by [BridgeScreen].
 */
data class BridgeUiState(
    val selectedTab: BridgeTab = BridgeTab.STUDIO,
    val transferPeer: TransferPeer = TransferPeer.IPHONE,
    // Studio state
    val studioVideo: StudioVideoInfo? = null,
    val studioPlan: StudioTrimPlan? = null,
    val studioCoverPreview: Bitmap? = null,
    /** Unturned raw frame used by Hold-to-Compare Original. */
    val studioRawCoverPreview: Bitmap? = null,
    val isLoadingPreview: Boolean = false,
    val studioCreatedResult: StudioCreatedResult? = null,
    val studioEdit: ClipEdit = ClipEdit(),
    /** The collage video that the size and position controls change. */
    val studioPanel: Int = 0,
    /** Still pictures of the added collage videos, by address. */
    val studioCollageStills: Map<String, Bitmap> = emptyMap(),
    /** The same pictures turned as they are shown, one for each added video. The page makes them. */
    val studioPanelStills: List<Bitmap?> = emptyList(),
    val studioPlayback: StudioPlayback? = null,
    val isLoadingPlayback: Boolean = false,
    val studioLoop: Boolean = false,
    val studioPreviewMode: StudioPreviewMode = StudioPreviewMode.LOCK_SCREEN,
    val studioTool: StudioTool = StudioTool.TIMELINE,
    /** Copies the video as it is and leaves the adjustments out. */
    val studioKeepOriginal: Boolean = false,
    /** Leaves the sound out of the photo. */
    val studioRemoveSound: Boolean = false,
    /** Writes the place and camera of the video into the photo. */
    val studioKeepInfo: Boolean = true,
    /** Small frames of the whole video, as far as they are read. */
    val studioFilmstrip: List<Bitmap> = emptyList(),
    /** Normalized mono audio peaks across the video (0..1), empty when silent. */
    val studioWaveform: List<Float> = emptyList(),
    val isFindingMoment: Boolean = false,
    /** What the last search for the best moment found. */
    val bestMomentNote: String? = null,
    /** How evenly the chosen clip moves, or null when it was not measured. */
    val studioMotion: FrameMotion? = null,
    /** Times of the frames in the chosen clip that only repeat the one before, in seconds from its start. */
    val studioRepeats: List<Double> = emptyList(),
    val isProbing: Boolean = false,
    val isCreating: Boolean = false,
    val creationStatus: String = "",
    val creationProgress: Float = 0f,
    val studioError: String? = null,
    val canUndo: Boolean = false,
    val canRedo: Boolean = false,
    // Several videos
    val isBatchOpen: Boolean = false,
    val batchItems: List<BatchItem<MadePhoto>> = emptyList(),
    val batchThumbs: Map<Int, Bitmap> = emptyMap(),
    val batchOptions: BatchOptions = BatchOptions(),
    val isBatchRunning: Boolean = false,
    val isBatchStopping: Boolean = false,
    val isBatchSaving: Boolean = false,
    val batchNotice: String? = null,
    // Transfer state (Scan + Host QR)
    val activeScanPurpose: ScanPurpose? = null,
    val selectedMedia: PickedMedia? = null,
    val manualUrl: String = "",
    val hostSession: HostSessionInfo? = null,
    val hostQrBitmap: Bitmap? = null,
    /** The shared photo, or the last one that arrived. */
    val hostPreview: Bitmap? = null,
    val isTransferring: Boolean = false,
    val transferStatus: String? = null,
    val transferProgress: Float? = null,
    val transferNotice: TransferNotice? = null,
    /** null while nothing is sent or received over any network. */
    val anywhere: AnywhereStep? = null,
    /** Shown above every page until it is answered and done. */
    val anywhereCall: AnywhereCall? = null,
    /** What a call has brought. Shown once. */
    val anywhereNews: String? = null,
    val rememberedDevices: List<P2pDevice> = emptyList(),
    // Check of a finished photo
    val isCheckOpen: Boolean = false,
    val isCheckingPhoto: Boolean = false,
    val photoCheck: PhotoCheck? = null,
    val photoCheckError: String? = null,
    // Recent history state
    val recentItems: List<RecentHistoryItem> = emptyList(),
    val photoTool: PhotoToolState? = null,
) {
    /** The adjustments that are really used. */
    val activeEdit: ClipEdit get() = if (studioKeepOriginal) ClipEdit() else studioEdit

    /** Sound does not fit a picture that runs backwards. */
    val cannotHaveSound: Boolean get() = activeEdit.direction != Playback.FORWARD

    /** Whether the photo gets a newly written video, or an exact copy. */
    val willEncode: Boolean
        get() {
            val hasRepeats = studioMotion?.repeated?.isNotEmpty() == true
            return studioVideo?.let { needsEncoding(it, activeEdit, studioKeepOriginal, hasRepeats, studioPlan?.startMs ?: 0L) } ?: false
        }

    /** A small video moves on the Lock Screen only when its motion is smoothed. */
    val isTooSmall: Boolean
        get() = studioVideo?.let { !activeEdit.changesSpeed && isSmallVideo(it, activeEdit) } ?: false

    /** The frame rate of the finished video. */
    private val writtenFps: Double
        get() {
            val plan = studioPlan
            val limit = LockScreen.LIMITS.maxFps
            return when {
                plan != null && timedClip(timing(plan)).condenses -> ClipEdit.LIMITS.wakeFps
                activeEdit.changesSpeed -> limit
                else -> studioVideo?.fps?.takeIf { it > 0 }?.coerceAtMost(limit) ?: 30.0
            }
        }

    private fun timing(plan: StudioTrimPlan) = activeEdit.timing(plan.clipDurationMs / 1000.0, plan.keyframeOffsetSec)

    /** What the Lock Screen plays before the main frame, in seconds of the chosen clip. */
    fun wakeWindow(plan: StudioTrimPlan): Double = wakeWindowSec(timing(plan), writtenFps)

    /** The share of the clip that has to pass before the main frame. */
    fun neededLeadIn(plan: StudioTrimPlan): Double = leadInShare(timing(plan), writtenFps)

    /** A video is open on the page in front. Its own bar is then the only one at the lower edge of a phone. */
    val isEditingVideo: Boolean get() = selectedTab == BridgeTab.STUDIO && studioVideo != null

    fun trimRange(video: StudioVideoInfo): TrimRange {
        val total = video.durationMs / 1000.0
        return TrimRange(
            total, minOf(StudioTrimDefaults.MIN_CLIP_MS / 1000.0, total), minOf(activeEdit.longestClipMs / 1000.0, total), video.fps,
        )
    }

    fun feel(range: TrimRange, clip: TrimClip, part: TrimPart): TrimFeel =
        trimFeel(range, clip, part, activeEdit.timing(clip.length, maxOf(0.0, clip.cover - clip.start)), writtenFps)

    val studioReadiness: StudioReadiness?
        get() {
            val video = studioVideo ?: return null
            val plan = studioPlan ?: return null
            return evaluateStudioReadiness(video, plan, activeEdit, studioKeepOriginal, studioMotion)
        }
}

/**
 * Unidirectional UI events dispatched from Composables and Activity to [BridgeViewModel].
 */
sealed class BridgeUiEvent {
    data class SelectTab(val tab: BridgeTab) : BridgeUiEvent()
    data class SelectTransferPeer(val peer: TransferPeer) : BridgeUiEvent()

    // Share Sheet intake
    data class IncomingSharedMedia(
        val uriString: String,
        val mimeTypeHint: String? = null,
    ) : BridgeUiEvent()

    // Standalone Studio events
    data class StudioVideoPicked(val uriString: String) : BridgeUiEvent()
    data class StudioClipChanged(val clip: TrimClip, val part: TrimPart) : BridgeUiEvent()
    /** While a finger is down the preview follows it; afterwards it shows the main frame again. */
    data class StudioScrubbing(val isHeld: Boolean) : BridgeUiEvent()
    /** A finger holds any control. Its whole way is one step for Undo. */
    data class StudioHeld(val isHeld: Boolean) : BridgeUiEvent()
    data object StudioUndo : BridgeUiEvent()
    data object StudioRedo : BridgeUiEvent()
    data class StudioPreviewModeSelected(val mode: StudioPreviewMode) : BridgeUiEvent()
    data class StudioToolSelected(val tool: StudioTool) : BridgeUiEvent()
    data class StudioKeepOriginalChanged(val keep: Boolean) : BridgeUiEvent()
    data class StudioRemoveSoundChanged(val remove: Boolean) : BridgeUiEvent()
    data class StudioKeepInfoChanged(val keep: Boolean) : BridgeUiEvent()
    data class StudioKeyframeChanged(val keyframeMs: Long) : BridgeUiEvent()
    /** [replay] shows a changed motion at once. */
    data class StudioEditChanged(val edit: ClipEdit, val replay: Boolean = false) : BridgeUiEvent()
    /** A finger moved the picture by a share of its panel, and two fingers changed its size. */
    data class StudioPictureMoved(val x: Double, val y: Double, val zoom: Double) : BridgeUiEvent()
    data class StudioPanelSelected(val panel: Int) : BridgeUiEvent()
    data class StudioCollageVideoPicked(val uriString: String) : BridgeUiEvent()
    data class StudioCollageVideoRemoved(val panel: Int) : BridgeUiEvent()
    /** A quarter turn clockwise of what is on the screen. Both turn the selected video. */
    data object StudioRotate : BridgeUiEvent()
    /** Left to right. */
    data object StudioFlip : BridgeUiEvent()
    /** Shows the chosen motion once more. */
    data object StudioReplay : BridgeUiEvent()
    data object StudioPlayClicked : BridgeUiEvent()
    data class StudioPlaybackEnded(val id: Int) : BridgeUiEvent()
    data object StudioLoopClicked : BridgeUiEvent()
    data object StudioFixClicked : BridgeUiEvent()
    data object StudioCreateMotionPhoto : BridgeUiEvent()
    data object StudioClearVideo : BridgeUiEvent()

    data object StudioFindBestMoment : BridgeUiEvent()

    // Several videos
    data object BatchOpened : BridgeUiEvent()
    data object BatchClosed : BridgeUiEvent()
    data class BatchVideosPicked(val uriStrings: List<String>) : BridgeUiEvent()
    data class BatchOptionsChanged(val options: BatchOptions) : BridgeUiEvent()
    data object BatchRun : BridgeUiEvent()
    data object BatchStop : BridgeUiEvent()
    data class BatchRetry(val id: Int) : BridgeUiEvent()
    data class BatchRemove(val id: Int) : BridgeUiEvent()
    data object BatchClear : BridgeUiEvent()
    data object BatchSaveAll : BridgeUiEvent()

    // Transfer events (Scan + Host)
    data class OpenScanner(val purpose: ScanPurpose) : BridgeUiEvent()
    data object CloseScanner : BridgeUiEvent()
    data class QrScanned(val rawContent: String) : BridgeUiEvent()
    /** [toLink] sends to the pasted link instead of opening the scanner. */
    data class MediaPickedForSend(val uriString: String, val toLink: Boolean) : BridgeUiEvent()
    data object ForgetSelectedMedia : BridgeUiEvent()
    data class MediaPickedForHost(val uriString: String) : BridgeUiEvent()
    data class ManualUrlChanged(val value: String) : BridgeUiEvent()
    data object ManualReceiveClicked : BridgeUiEvent()
    data object ManualSendClicked : BridgeUiEvent()
    data object StartHostReceive : BridgeUiEvent()
    data class SelectHostEndpoint(val index: Int) : BridgeUiEvent()
    data object StopHostSession : BridgeUiEvent()

    // Any network
    /** Sends the picked file, or first the one at [uriString]. */
    /** Without files it is the one that was picked before. */
    data class AnywhereSend(val uriStrings: List<String> = emptyList()) : BridgeUiEvent()
    data class AnywhereReceive(val code: String) : BridgeUiEvent()
    data class AnywhereAnswer(val allow: Boolean, val remember: Boolean = false) : BridgeUiEvent()
    /** The remembered device the next thing goes to; null for a new code. */
    data class AnywhereSendTo(val id: String?) : BridgeUiEvent()
    data class AnywhereAcceptsAll(val id: String, val acceptsAll: Boolean) : BridgeUiEvent()
    data class AnywhereCallAnswer(val allow: Boolean, val always: Boolean = false) : BridgeUiEvent()
    data object AnywhereCallStop : BridgeUiEvent()
    data object AnywhereNewsShown : BridgeUiEvent()

    /** The app came to the screen or left it. */
    data class ScreenChanged(val isVisible: Boolean) : BridgeUiEvent()
    data class AnywhereForget(val id: String) : BridgeUiEvent()
    data object AnywhereStop : BridgeUiEvent()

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
    data object ClearRecent : BridgeUiEvent()
    data class PhotoToolStarted(val item: RecentHistoryItem, val tool: PhotoTool) : BridgeUiEvent()
    data class CoverPicked(val itemId: String, val uriString: String) : BridgeUiEvent()
    data object CoverSaved : BridgeUiEvent()
    /** Also stops a tool that is at work. */
    data object PhotoToolClosed : BridgeUiEvent()
    data object OpenPhotoCheck : BridgeUiEvent()
    data class PhotoPickedForCheck(val uriString: String) : BridgeUiEvent()
    data object ClosePhotoCheck : BridgeUiEvent()
}
