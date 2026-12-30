package com.livephotostudio.bridge.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.os.Build
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.data.ExportJournal
import com.livephotostudio.bridge.data.MediaStoreRepository
import com.livephotostudio.bridge.data.RecentHistoryStore
import com.livephotostudio.bridge.domain.BatchItem
import com.livephotostudio.bridge.domain.BatchOptions
import com.livephotostudio.bridge.domain.BatchQueue
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.HostMode
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.MediaRepository
import com.livephotostudio.bridge.domain.PickedMedia
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.RecentItemSource
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.domain.StudioPreviewMode
import com.livephotostudio.bridge.domain.StudioStep
import com.livephotostudio.bridge.domain.StudioTool
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferPeer
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.domain.UndoSteps
import com.livephotostudio.bridge.domain.clampTrimWindow
import com.livephotostudio.bridge.domain.fixedTrimWindow
import com.livephotostudio.bridge.domain.flipped
import com.livephotostudio.bridge.domain.length
import com.livephotostudio.bridge.domain.lockScreenFix
import com.livephotostudio.bridge.domain.recommendedTrimWindow
import com.livephotostudio.bridge.domain.rotated
import com.livephotostudio.bridge.domain.sourceMoment
import com.livephotostudio.bridge.domain.startingEdit
import com.livephotostudio.bridge.domain.shownVideos
import com.livephotostudio.bridge.domain.turned
import com.livephotostudio.bridge.domain.withFraming
import com.livephotostudio.bridge.media.AudioWaveform
import com.livephotostudio.bridge.media.ClipFrames
import com.livephotostudio.bridge.media.Filmstrip
import com.livephotostudio.bridge.media.MadePhoto
import com.livephotostudio.bridge.media.MotionMeter
import com.livephotostudio.bridge.media.PhotoTools
import com.livephotostudio.bridge.media.PreviewClip
import com.livephotostudio.bridge.media.PreviewLoader
import com.livephotostudio.bridge.media.VideoMotionPhotoCreator
import com.livephotostudio.bridge.media.frameOnScreenUs
import com.livephotostudio.bridge.media.frameTimesUs
import com.livephotostudio.bridge.network.AnywhereTransfer
import com.livephotostudio.bridge.network.LocalHttpServer
import com.livephotostudio.bridge.network.NetworkUtils
import com.livephotostudio.bridge.network.TransferClient
import com.livephotostudio.bridge.qr.QrCodeBitmap
import com.livephotostudio.core.PanelFraming
import com.livephotostudio.core.P2pEvent
import com.livephotostudio.core.P2pItem
import com.livephotostudio.core.P2pKind
import com.livephotostudio.core.P2pLink
import com.livephotostudio.core.P2pMe
import com.livephotostudio.core.P2pOffer
import com.livephotostudio.core.PixelRect
import com.livephotostudio.core.Playback
import com.livephotostudio.core.TrimClip
import com.livephotostudio.core.TrimPart
import com.livephotostudio.core.Verdict
import com.livephotostudio.core.bestMoment
import com.livephotostudio.core.isP2pCode
import com.livephotostudio.core.p2pMaxItems
import com.livephotostudio.core.limitedFraming
import com.livephotostudio.core.panelStartOffset
import com.livephotostudio.core.splitMotionPhoto
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.nio.charset.StandardCharsets
import java.util.Locale
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.math.roundToLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * Unidirectional Data Flow (UDF) ViewModel coordinating the standalone on-device Motion Photo
 * Studio, bidirectional LAN QR transfers, MediaStore gallery integration, and Recent history.
 */
class BridgeViewModel(application: Application) : AndroidViewModel(application) {

    private val appContext = application.applicationContext
    private val mediaRepository: MediaRepository = MediaStoreRepository(appContext)
    private val historyStore = RecentHistoryStore(appContext)
    private val transferClient = TransferClient()

    private val _uiState = MutableStateFlow(BridgeUiState())
    val uiState: StateFlow<BridgeUiState> = _uiState.asStateFlow()

    private var activeServer: LocalHttpServer? = null
    private var hostedTempFile: File? = null
    private var previewExtractJob: Job? = null
    private var motionJob: Job? = null
    private var filmstripJob: Job? = null
    private var waveformJob: Job? = null
    private var bestMomentJob: Job? = null
    private var batchJob: Job? = null
    private val batchThumbLock = Mutex()
    private var checkJob: Job? = null
    private var isScrubbing = false
    private var isReadingLive = false
    private var wantedLiveMs: Long? = null
    private var playbackJob: Job? = null
    private var playbackId = 0
    private var playbackClips: Map<String, PreviewClip> = emptyMap()
    private val undoSteps = UndoSteps<StudioStep>()
    private var stepJob: Job? = null
    private var isHeld = false
    private val photoTools = PhotoTools(appContext, mediaRepository, historyStore)
    private var toolJob: Job? = null
    private val anywhere = AnywhereTransfer(
        // Never part of a backup: it holds the secrets shared with the remembered devices.
        P2pMe(Build.MODEL, File(appContext.noBackupFilesDir, "anywhere-devices.json").path),
        ::onAnywhereCall,
        ::onAnywhereEvent,
    )
    private val networkWatch = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) = anywhere.networkChanged()
    }
    private var anywhereJob: Job? = null
    private var anywhereReceiver: String? = null
    private var sentCount: Int? = null
    private val arrivals = CopyOnWriteArrayList<P2pEvent.Arrived>()
    private val called = CopyOnWriteArrayList<P2pEvent.Arrived>()
    private var isVisible = false
    private val inboxDir = File(appContext.cacheDir, "anywhere-inbox")
    private val sentDir = File(appContext.cacheDir, "anywhere-out")
    private val receivedDir = File(appContext.cacheDir, "anywhere-in")

    /** Finished photos of a batch wait here until they are saved. */
    private val batchDir = File(appContext.cacheDir, "batch")
    private val journal = ExportJournal(appContext.cacheDir)
    private val batch: BatchQueue<MadePhoto> = BatchQueue(
        convert = ::convertForBatch,
        judge = { it.verdict },
        describeError = { appContext.getString(R.string.studio_error_create, it.message ?: it.javaClass.simpleName) },
        discard = { it.file.delete() },
        onChange = ::showBatch,
    )

    init {
        // Left over when the app was closed during a batch.
        batchDir.listFiles()?.forEach { it.delete() }
        File(appContext.cacheDir, "photo-tools").deleteRecursively()
        sentDir.deleteRecursively()
        receivedDir.deleteRecursively()
        inboxDir.deleteRecursively()
        _uiState.update { it.copy(rememberedDevices = anywhere.devices()) }
        appContext.getSystemService(ConnectivityManager::class.java)?.registerDefaultNetworkCallback(networkWatch)
        journal.collectAfterLaunch()?.let { cutOff ->
            showStudioError(appContext.getString(R.string.studio_error_interrupted, cutOff.percent, cutOff.peakMb))
        }
        viewModelScope.launch {
            val items = historyStore.loadAll()
            _uiState.update { it.copy(recentItems = items) }
        }
    }

    /** Reads a finished moving photo. The photo itself is not changed. */
    private fun checkPhoto(uriString: String) {
        checkJob?.cancel()
        _uiState.update { it.copy(isCheckingPhoto = true, photoCheck = null, photoCheckError = null) }
        checkJob = viewModelScope.launch {
            var copy: File? = null
            val video = File(appContext.cacheDir, "check-${UUID.randomUUID()}.mp4")
            try {
                val file = mediaRepository.copyToTempFile(uriString, "check_").also { copy = it }
                val check = withContext(Dispatchers.IO) {
                    val found = splitMotionPhoto(file.path, null, video.path)
                    val uri = Uri.fromFile(video)
                    val info = VideoMotionPhotoCreator.probeVideo(appContext, uri)
                    PhotoTools.check(appContext, info, found.presentationTimestampUs) { ensureActive() }
                }
                _uiState.update { it.copy(isCheckingPhoto = false, photoCheck = check) }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                _uiState.update { it.copy(isCheckingPhoto = false, photoCheckError = appContext.getString(R.string.photo_check_error)) }
            } finally {
                video.delete()
                copy?.delete()
            }
        }
    }

    suspend fun loadRecentThumbnail(item: RecentHistoryItem): Bitmap? =
        historyStore.loadThumbnail(item)

    fun onEvent(event: BridgeUiEvent) {
        when (event) {
            is BridgeUiEvent.SelectTab -> {
                if (event.tab != _uiState.value.selectedTab) stopPreview()
                _uiState.update { it.copy(selectedTab = event.tab) }
            }
            is BridgeUiEvent.SelectTransferPeer -> _uiState.update { it.copy(transferPeer = event.peer) }

            is BridgeUiEvent.IncomingSharedMedia -> handleIncomingSharedMedia(
                uriString = event.uriString,
                mimeTypeHint = event.mimeTypeHint,
            )

            BridgeUiEvent.OpenPhotoCheck -> _uiState.update { it.copy(isCheckOpen = true) }
            is BridgeUiEvent.PhotoPickedForCheck -> checkPhoto(event.uriString)
            BridgeUiEvent.ClosePhotoCheck -> {
                checkJob?.cancel()
                _uiState.update { it.copy(isCheckOpen = false, isCheckingPhoto = false, photoCheck = null, photoCheckError = null) }
            }

            // Studio events
            is BridgeUiEvent.StudioVideoPicked -> loadStudioVideo(event.uriString)
            is BridgeUiEvent.StudioEditChanged -> {
                changeEdit { event.edit }
                if (event.replay) playPreview()
            }
            is BridgeUiEvent.StudioPictureMoved -> movePicture(event)
            BridgeUiEvent.StudioRotate -> _uiState.value.studioVideo?.let { video ->
                turnVideo { edit -> editedPanel(edit).let { edit.rotated(if (it == 0) video else edit.collageVideos[it - 1], it) } }
            }
            BridgeUiEvent.StudioFlip -> turnVideo { it.flipped(editedPanel(it)) }
            is BridgeUiEvent.StudioPanelSelected -> _uiState.update { it.copy(studioPanel = event.panel) }
            is BridgeUiEvent.StudioCollageVideoPicked -> addCollageVideo(event.uriString)
            is BridgeUiEvent.StudioCollageVideoRemoved -> removeCollageVideo(event.panel)
            BridgeUiEvent.StudioReplay -> playPreview()
            BridgeUiEvent.StudioPlayClicked -> {
                val state = _uiState.value
                if (state.studioPlayback != null || state.isLoadingPlayback) stopPreview() else playPreview()
            }
            is BridgeUiEvent.StudioPlaybackEnded -> if (event.id == _uiState.value.studioPlayback?.id) stopPreview()
            BridgeUiEvent.StudioLoopClicked -> {
                _uiState.update { it.copy(studioLoop = !it.studioLoop) }
                if (_uiState.value.studioLoop && _uiState.value.studioPlayback == null) playPreview()
            }
            is BridgeUiEvent.StudioClipChanged -> updateClip(event.clip, event.part)
            BridgeUiEvent.StudioFindBestMoment -> findBestMoment()
            is BridgeUiEvent.StudioScrubbing -> setScrubbing(event.isHeld)
            is BridgeUiEvent.StudioHeld -> {
                isHeld = event.isHeld
                if (!event.isHeld) keepStepSoon()
            }
            BridgeUiEvent.StudioUndo -> goToStep(isBack = true)
            BridgeUiEvent.StudioRedo -> goToStep(isBack = false)
            is BridgeUiEvent.StudioKeyframeChanged -> updateMainFrame(event.keyframeMs)
            is BridgeUiEvent.StudioPreviewModeSelected -> {
                stopPreview()
                _uiState.update { it.copy(studioPreviewMode = event.mode) }
            }
            is BridgeUiEvent.StudioToolSelected -> _uiState.update { it.copy(studioTool = event.tool) }
            is BridgeUiEvent.StudioKeepOriginalChanged -> {
                stopPreview()
                _uiState.update { it.copy(studioKeepOriginal = event.keep, studioCreatedResult = null) }
                shortenClip()
                refreshStills(debounceMs = 0L)
                keepStepSoon()
            }
            is BridgeUiEvent.StudioRemoveSoundChanged ->
                _uiState.update { it.copy(studioRemoveSound = event.remove, studioCreatedResult = null) }
            is BridgeUiEvent.StudioKeepInfoChanged ->
                _uiState.update { it.copy(studioKeepInfo = event.keep, studioCreatedResult = null) }
            BridgeUiEvent.StudioFixClicked -> fixForIphone()
            BridgeUiEvent.StudioCreateMotionPhoto -> createStudioMotionPhoto()
            BridgeUiEvent.StudioClearVideo -> clearStudioVideo()

            // Several videos
            BridgeUiEvent.BatchOpened -> _uiState.update { it.copy(isBatchOpen = true) }
            BridgeUiEvent.BatchClosed -> _uiState.update { it.copy(isBatchOpen = false) }
            is BridgeUiEvent.BatchVideosPicked -> addToBatch(event.uriStrings)
            is BridgeUiEvent.BatchOptionsChanged -> _uiState.update { it.copy(batchOptions = event.options) }
            BridgeUiEvent.BatchRun -> runBatch()
            BridgeUiEvent.BatchStop -> batch.stop()
            is BridgeUiEvent.BatchRetry -> batch.retry(event.id)
            is BridgeUiEvent.BatchRemove -> if (!_uiState.value.isBatchSaving) batch.remove(event.id)
            BridgeUiEvent.BatchClear -> if (!_uiState.value.isBatchSaving) batch.clear()
            BridgeUiEvent.BatchSaveAll -> saveBatch()

            // Transfer events
            is BridgeUiEvent.OpenScanner -> openScanner(event.purpose)
            BridgeUiEvent.CloseScanner -> _uiState.update { it.copy(activeScanPurpose = null) }
            is BridgeUiEvent.QrScanned -> handleScannedQr(event.rawContent)
            is BridgeUiEvent.MediaPickedForSend -> prepareSend(event.uriString, toLink = event.toLink)
            BridgeUiEvent.ForgetSelectedMedia -> _uiState.update { it.copy(selectedMedia = null) }

            is BridgeUiEvent.MediaPickedForHost -> startHostSendSession(event.uriString)
            is BridgeUiEvent.ManualUrlChanged -> _uiState.update { it.copy(manualUrl = event.value) }
            BridgeUiEvent.ManualReceiveClicked -> receiveFromUrl(_uiState.value.manualUrl)
            BridgeUiEvent.ManualSendClicked -> sendToUrl(_uiState.value.manualUrl)
            BridgeUiEvent.StartHostReceive -> startHostReceiveSession()
            is BridgeUiEvent.SelectHostEndpoint -> selectHostEndpoint(event.index)
            BridgeUiEvent.StopHostSession -> stopHostServer()

            // Any network
            is BridgeUiEvent.AnywhereSend -> sendAnywhere(event.uriStrings)
            is BridgeUiEvent.AnywhereReceive -> receiveAnywhere(event.code)
            is BridgeUiEvent.AnywhereAnswer -> {
                _uiState.update { it.copy(anywhere = AnywhereStep.Preparing) }
                anywhere.answer(event.allow, event.remember)
            }
            is BridgeUiEvent.AnywhereSendTo -> anywhereReceiver = event.id
            is BridgeUiEvent.AnywhereAcceptsAll ->
                _uiState.update { it.copy(rememberedDevices = anywhere.setAcceptsAll(event.id, event.acceptsAll)) }
            is BridgeUiEvent.AnywhereCallAnswer -> {
                // It may have ended a moment before the tap.
                _uiState.update {
                    if (it.anywhereCall is AnywhereCall.Question) it.copy(anywhereCall = if (event.allow) AnywhereCall.Working else null) else it
                }
                anywhere.answerCall(event.allow, event.always)
            }
            BridgeUiEvent.AnywhereCallStop -> {
                _uiState.update { it.copy(anywhereCall = null) }
                anywhere.stopCall()
            }
            BridgeUiEvent.AnywhereNewsShown -> _uiState.update { it.copy(anywhereNews = null) }
            is BridgeUiEvent.ScreenChanged -> {
                isVisible = event.isVisible
                if (isVisible) anywhere.openInbox(inboxDir.apply { mkdirs() }) else closeInboxWhenIdle()
            }
            is BridgeUiEvent.AnywhereForget -> _uiState.update { it.copy(rememberedDevices = anywhere.forget(event.id)) }
            BridgeUiEvent.AnywhereStop -> stopAnywhere()

            // Cross-tab & Recent actions
            is BridgeUiEvent.HostExistingMotionPhoto -> {
                val uri = resolveShareableUri(event.localCopyPath, event.contentUri)
                startHostSendSession(uri)
            }

            is BridgeUiEvent.ScanSendExistingMotionPhoto -> {
                val uri = resolveShareableUri(event.localCopyPath, event.contentUri)
                prepareSend(uri, toLink = false)
            }

            is BridgeUiEvent.DeleteRecentItem -> deleteRecentItem(event.id)
            BridgeUiEvent.ClearRecent -> viewModelScope.launch {
                val left = historyStore.clear()
                _uiState.update { it.copy(recentItems = left) }
            }
            is BridgeUiEvent.PhotoToolStarted -> usePhotoTool(event.item, event.tool)
            is BridgeUiEvent.CoverPicked -> showCover(event.itemId, event.uriString)
            BridgeUiEvent.CoverSaved -> _uiState.value.photoTool?.let { usePhotoTool(it.item, PhotoTool.COVER, it.cover) }
            BridgeUiEvent.PhotoToolClosed -> {
                toolJob?.cancel()
                _uiState.update { it.copy(photoTool = null) }
            }
        }
    }

    private fun handleIncomingSharedMedia(uriString: String, mimeTypeHint: String?) {
        val uri = Uri.parse(uriString)
        val resolvedType = mimeTypeHint
            ?.takeIf { it.isNotBlank() && it != "*/*" }
            ?: appContext.contentResolver.getType(uri)
            ?: ""
        val lowerPath = uriString.lowercase(Locale.US)
        val isVideo = resolvedType.startsWith("video/", ignoreCase = true) ||
            lowerPath.endsWith(".mp4") ||
            lowerPath.endsWith(".mov") ||
            lowerPath.endsWith(".m4v") ||
            lowerPath.endsWith(".mkv") ||
            lowerPath.endsWith(".webm")

        if (isVideo) {
            // Open Studio with the shared video AND pre-load it for raw transfer if user switches tabs.
            loadStudioVideo(uriString)
            inspectPickedMediaForSend(
                uriString = uriString,
                switchToTransfer = false,
            )
        } else {
            inspectPickedMediaForSend(
                uriString = uriString,
                switchToTransfer = true,
            )
        }
    }

    private fun loadStudioVideo(uriString: String) {
        previewExtractJob?.cancel()
        motionJob?.cancel()
        stopSearch()
        viewModelScope.launch {
            stopPreview()
            _uiState.update {
                it.copy(
                    selectedTab = BridgeTab.STUDIO,
                    isBatchOpen = false,
                    isProbing = true,
                    studioError = null,
                    studioCreatedResult = null,
                )
            }
            try {
                val uri = Uri.parse(uriString)
                val info = VideoMotionPhotoCreator.probeVideo(appContext, uri)
                val plan = recommendedTrimWindow(info.durationMs)
                _uiState.update {
                    it.copy(
                        studioVideo = info,
                        studioPlan = plan,
                        studioCoverPreview = null,
                        studioEdit = startingEdit(info),
                        studioPanel = 0,
                        studioCollageStills = emptyMap(),
                        studioKeepOriginal = false,
                        studioRemoveSound = false,
                        studioKeepInfo = true,
                        studioFilmstrip = emptyList(),
                        studioWaveform = emptyList(),
                        studioMotion = null,
                        studioRepeats = emptyList(),
                        isLoadingPreview = true,
                        isProbing = false,
                    )
                }
                stepJob?.cancel()
                isHeld = false
                undoSteps.reset(currentStep())
                showSteps()
                refreshStills(debounceMs = 0L)
                measureMotion()
                loadFilmstrip(info)
            } catch (e: Exception) {
                _uiState.update {
                    it.copy(
                        isProbing = false,
                        isLoadingPreview = false,
                        studioError = appContext.getString(R.string.studio_error_probe, e.message ?: e.javaClass.simpleName),
                    )
                }
            }
        }
    }

    private val longestClipMs: Long get() = _uiState.value.activeEdit.longestClipMs

    /** A clip that was chosen to be condensed is too long once it is not condensed any more. */
    private fun shortenClip() {
        val plan = _uiState.value.studioPlan ?: return
        if (plan.clipDurationMs > longestClipMs) updateMainFrame(plan.keyframeMs)
    }

    /** The clip as the trimmer has moved it. */
    private fun updateClip(clip: TrimClip, part: TrimPart) {
        if (part == TrimPart.COVER) return updateMainFrame((clip.cover * 1000).roundToLong())
        val video = _uiState.value.studioVideo ?: return
        fun ms(seconds: Double) = (seconds * 1000).roundToLong()
        val plan = clampTrimWindow(video.durationMs, ms(clip.start), ms(clip.length), ms(clip.cover), longestClipMs)
        val lastFrameMs = (1500 / (if (video.fps > 0) video.fps else 30.0)).roundToLong()
        changePlan(
            plan,
            // A finger on a handle wants to see where the clip starts or ends.
            shownMs = when (part) {
                TrimPart.START -> plan.startMs
                TrimPart.END -> maxOf(plan.startMs, plan.endMs - lastFrameMs)
                else -> mainFrameMs(plan)
            },
        )
    }

    private fun updateMainFrame(keyframeMs: Long) {
        val video = _uiState.value.studioVideo ?: return
        val current = _uiState.value.studioPlan ?: return
        val plan = clampTrimWindow(video.durationMs, current.startMs, current.clipDurationMs, keyframeMs, longestClipMs)
        changePlan(plan, shownMs = mainFrameMs(plan))
    }

    /** About where in the video the picture of the main frame comes from. A clip in reverse shows another one there. */
    private fun mainFrameMs(plan: StudioTrimPlan): Long {
        val length = plan.clipDurationMs / 1000.0
        return plan.startMs + (_uiState.value.activeEdit.direction.sourceMoment(plan.keyframeOffsetSec, length) * 1000).roundToLong()
    }

    /** [shownMs] is the frame to show while a finger is down. */
    private fun changePlan(plan: StudioTrimPlan, shownMs: Long) {
        val old = _uiState.value.studioPlan
        if (plan == old || _uiState.value.isCreating) return
        stopPreview()
        stopSearch()
        _uiState.update { it.copy(studioPlan = plan, studioCreatedResult = null) }
        if (plan.startMs != old?.startMs || plan.endMs != old.endMs) {
            _uiState.update { it.copy(studioRepeats = emptyList()) }
            measureMotion()
        }
        if (isScrubbing) showLive(shownMs) else refreshStills(debounceMs = 85L)
        keepStepSoon()
    }

    // Undo and Redo

    private fun currentStep(): StudioStep? = _uiState.value.let { state ->
        state.studioPlan?.let { StudioStep(it, state.studioEdit, state.studioKeepOriginal) }
    }

    /** A drag is one step: it is kept once no finger is down and nothing has changed for a moment. */
    private fun keepStepSoon() {
        stepJob?.cancel()
        if (isHeld || isScrubbing) return
        stepJob = viewModelScope.launch {
            delay(450L)
            keepStep()
        }
    }

    private fun keepStep() {
        stepJob?.cancel()
        currentStep()?.let { undoSteps.add(it) }
        showSteps()
    }

    private fun showSteps() = _uiState.update { it.copy(canUndo = undoSteps.canUndo, canRedo = undoSteps.canRedo) }

    private fun goToStep(isBack: Boolean) {
        val before = _uiState.value
        val old = before.studioPlan ?: return
        if (before.isCreating || isHeld || isScrubbing) return
        keepStep() // a change that is still waiting
        val step = (if (isBack) undoSteps.undo() else undoSteps.redo()) ?: return
        stopPreview()
        stopSearch()
        val hasOtherRange = step.plan.startMs != old.startMs || step.plan.endMs != old.endMs
        _uiState.update {
            it.copy(
                studioPlan = step.plan,
                studioEdit = step.edit,
                studioKeepOriginal = step.keepOriginal,
                studioPanel = 0,
                studioCreatedResult = null,
                studioRepeats = if (hasOtherRange) emptyList() else it.studioRepeats,
                studioPreviewMode = if (step.edit != before.studioEdit) StudioPreviewMode.LOCK_SCREEN else it.studioPreviewMode,
            )
        }
        if (hasOtherRange) measureMotion()
        refreshStills(debounceMs = 0L)
        showSteps()
    }

    // Tools for a finished photo

    /** [cover] is the picture for a new cover, which was shown before. */
    private fun usePhotoTool(item: RecentHistoryItem, tool: PhotoTool, cover: String? = null) {
        val state = _uiState.value
        if (toolJob?.isCompleted == false || state.isCreating || state.isBatchRunning || state.isBatchSaving) return
        val preview = state.photoTool?.coverPreview?.takeIf { cover != null }
        runTool(PhotoToolState(item, tool, cover = cover, coverPreview = preview)) {
            val address = resolveShareableUri(item.localCopyPath, item.contentUri)
            fun show(progress: Float) = _uiState.update { it.copy(photoTool = it.photoTool?.copy(progress = progress)) }
            val saved = when (tool) {
                PhotoTool.FILES -> photoTools.saveFiles(item, address)
                PhotoTool.GIF -> photoTools.saveGif(item, address, ::show)
                PhotoTool.FRAMES -> photoTools.saveFrames(item, address, ::show)
                PhotoTool.COVER -> {
                    photoTools.saveWithCover(item, address, cover ?: throw IOException("No picture"))
                    emptyList()
                }
            }
            it.copy(isWorking = false, isDone = true, saved = saved)
        }
    }

    private fun showCover(itemId: String, picture: String) {
        val item = _uiState.value.recentItems.firstOrNull { it.id == itemId } ?: return
        if (toolJob?.isCompleted == false) return
        runTool(PhotoToolState(item, PhotoTool.COVER, cover = picture)) {
            val preview = photoTools.previewCover(resolveShareableUri(item.localCopyPath, item.contentUri), picture)
            it.copy(isWorking = false, coverPreview = preview)
        }
    }

    private fun runTool(start: PhotoToolState, work: suspend (PhotoToolState) -> PhotoToolState) {
        _uiState.update { it.copy(photoTool = start) }
        toolJob = viewModelScope.launch {
            try {
                val done = work(start)
                _uiState.update { it.copy(photoTool = done) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) { // also a picture that does not fit into memory
                val text = appContext.getString(R.string.tools_error, e.message ?: e.javaClass.simpleName)
                _uiState.update { it.copy(photoTool = start.copy(isWorking = false, error = text)) }
            } finally {
                // A copy can be finished although it was cancelled in the last moment.
                if (start.tool == PhotoTool.COVER) {
                    withContext(NonCancellable) {
                        val items = historyStore.loadAll()
                        _uiState.update { it.copy(recentItems = items) }
                    }
                }
            }
        }
    }

    /** Reads the chosen clip once the finger rests. The last result stays until then, so nothing flickers. */
    private fun measureMotion() {
        motionJob?.cancel()
        val video = _uiState.value.studioVideo ?: return
        val plan = _uiState.value.studioPlan ?: return
        motionJob = viewModelScope.launch {
            delay(350L)
            val reading = withContext(Dispatchers.IO) {
                try {
                    MotionMeter.measure(appContext, Uri.parse(video.uriString), plan.startMs * 1000L, plan.endMs * 1000L) {
                        ensureActive()
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    null // such a clip is converted as it is
                }
            }
            val repeats = reading?.repeatedTimes.orEmpty()
            val before = _uiState.value
            _uiState.update { it.copy(studioMotion = reading?.motion, studioRepeats = repeats) }
            // Frames that are left out move the others, and with them the main frame of a clip that is turned.
            if (before.activeEdit.direction != Playback.FORWARD && repeats != before.studioRepeats && !isScrubbing) {
                refreshStills(debounceMs = 0L)
            }
        }
    }

    /** Looks through the beginning of the video for a good clip. A new video or clip and an export end the search. */
    private fun findBestMoment() {
        val state = _uiState.value
        val video = state.studioVideo ?: return
        if (state.isFindingMoment || state.isCreating || batchJob?.isActive == true) return
        stopPreview()
        _uiState.update { it.copy(isFindingMoment = true, bestMomentNote = null, studioError = null) }
        bestMomentJob = viewModelScope.launch {
            try {
                val found = withContext(Dispatchers.Default) {
                    val frames = MotionMeter.scan(appContext, Uri.parse(video.uriString), video.durationMs) { ensureActive() }
                    bestMoment(frames, video.durationMs / 1000.0)
                }
                bestMomentJob = null // finished, so nothing below cancels it
                stopSearch()
                if (found == null) {
                    _uiState.update { it.copy(bestMomentNote = appContext.getString(R.string.best_moment_none)) }
                    return@launch
                }
                fun ms(seconds: Double) = (seconds * 1000).roundToLong()
                val plan = clampTrimWindow(video.durationMs, ms(found.startSec), ms(found.durationSec), ms(found.keyframeSec))
                changePlan(plan, shownMs = mainFrameMs(plan))
                val start = String.format(Locale.US, "%.1f", plan.startMs / 1000.0)
                _uiState.update { it.copy(bestMomentNote = appContext.getString(R.string.best_moment_found, start)) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                stopSearch()
                showStudioError(appContext.getString(R.string.studio_error_probe, e.message ?: e.javaClass.simpleName))
            }
        }
    }

    /** Ends a search, if there is one, and forgets what the last one found. */
    private fun stopSearch() {
        bestMomentJob?.cancel()
        _uiState.update { it.copy(isFindingMoment = false, bestMomentNote = null) }
    }

    private fun showBatch() = _uiState.update { state ->
        val ids = batch.items.map { it.id }.toSet()
        state.copy(
            batchItems = batch.items,
            batchThumbs = state.batchThumbs.filterKeys { it in ids },
            isBatchRunning = batch.isRunning,
            isBatchStopping = batch.isStopping,
            batchNotice = null,
        )
    }

    private fun addToBatch(uriStrings: List<String>) {
        if (uriStrings.isEmpty()) return
        _uiState.update { it.copy(isBatchOpen = true) }
        viewModelScope.launch {
            val added = batch.add(uriStrings.map { it to VideoMotionPhotoCreator.videoName(appContext, Uri.parse(it)) })
            // One after the other, however many videos were chosen.
            batchThumbLock.withLock {
                for (item in added) {
                    val thumb = VideoMotionPhotoCreator.extractCoverFrame(appContext, Uri.parse(item.uriString), 500_000L, 160)
                    if (thumb != null && batch.items.any { it.id == item.id }) {
                        _uiState.update { it.copy(batchThumbs = it.batchThumbs + (item.id to thumb)) }
                    }
                }
            }
        }
    }

    private fun runBatch() {
        val state = _uiState.value
        if (state.isCreating || state.isBatchSaving || batchJob?.isActive == true) return
        stopPreview()
        playbackClips = emptyMap()
        val search = bestMomentJob
        stopSearch()
        batchJob = viewModelScope.launch {
            search?.join()
            batch.run(state.batchOptions)
        }
    }

    /** The clip and the adjustments are those a newly opened video starts with. */
    private suspend fun convertForBatch(item: BatchItem<MadePhoto>, options: BatchOptions): MadePhoto {
        val uri = Uri.parse(item.uriString)
        val info = VideoMotionPhotoCreator.probeVideo(appContext, uri)
        batchDir.mkdirs()
        val output = File(batchDir, "${UUID.randomUUID()}.jpg")
        try {
            return journal.during(viewModelScope) {
                VideoMotionPhotoCreator.makePhoto(
                    context = appContext,
                    uri = uri,
                    videoInfo = info,
                    plan = recommendedTrimWindow(info.durationMs),
                    output = output,
                    edit = startingEdit(info),
                    removeSound = options.removeSound,
                    keepInfo = options.keepInfo,
                    onStepProgress = journal::reached,
                )
            }
        } catch (e: Exception) {
            output.delete()
            throw e
        }
    }

    private fun saveBatch() {
        val state = _uiState.value
        if (state.isCreating || state.isBatchSaving || batchJob?.isActive == true) return
        _uiState.update { it.copy(isBatchSaving = true) }
        viewModelScope.launch {
            val (count, problem) = batch.saveAll { VideoMotionPhotoCreator.savePhoto(it, mediaRepository, historyStore) }
            val notice = if (problem != null) {
                appContext.getString(R.string.batch_save_failed, problem.message ?: problem.javaClass.simpleName)
            } else {
                appContext.resources.getQuantityString(R.plurals.batch_saved, count, count)
            }
            val history = historyStore.loadAll()
            _uiState.update { it.copy(isBatchSaving = false, batchNotice = notice, recentItems = history) }
        }
    }

    /** Waits for the main frame, which matters more. The frames then appear one by one. */
    private fun loadFilmstrip(video: StudioVideoInfo) {
        filmstripJob?.cancel()
        waveformJob?.cancel()
        val mainFrame = previewExtractJob
        filmstripJob = viewModelScope.launch {
            mainFrame?.join()
            try {
                Filmstrip.load(appContext, video).collect { frames -> _uiState.update { it.copy(studioFilmstrip = frames) } }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // The bar works without pictures.
            }
        }
        if (video.hasAudio) {
            waveformJob = viewModelScope.launch {
                mainFrame?.join()
                val peaks = AudioWaveform.load(appContext, video)
                if (_uiState.value.studioVideo?.uriString == video.uriString) {
                    _uiState.update { it.copy(studioWaveform = peaks) }
                }
            }
        }
    }

    private fun setScrubbing(isHeld: Boolean) {
        if (isHeld == isScrubbing) return
        isScrubbing = isHeld
        if (!isHeld) {
            wantedLiveMs = null
            refreshStills(debounceMs = 85L)
            keepStepSoon()
        }
    }

    /** Reads one small frame at a time and always continues with the newest position, so the picture keeps moving. */
    private fun showLive(timeMs: Long) {
        previewExtractJob?.cancel()
        _uiState.update { it.copy(isLoadingPreview = false) }
        wantedLiveMs = timeMs
        if (isReadingLive) return
        val video = _uiState.value.studioVideo ?: return
        isReadingLive = true
        viewModelScope.launch {
            try {
                while (true) {
                    val next = wantedLiveMs ?: break
                    wantedLiveMs = null
                    val still = VideoMotionPhotoCreator.extractCoverFrame(
                        appContext, Uri.parse(video.uriString), next * 1000L, maxDimension = 640,
                    ) ?: continue
                    if (isScrubbing && _uiState.value.studioVideo?.uriString == video.uriString) {
                        _uiState.update { it.copy(studioCoverPreview = still) }
                    }
                }
            } finally {
                isReadingLive = false
            }
        }
    }

    private fun fixForIphone() {
        val video = _uiState.value.studioVideo ?: return
        val plan = _uiState.value.studioPlan ?: return
        val state = _uiState.value
        if (state.isCreating) return
        val fix = lockScreenFix(video, plan, state.activeEdit, state.studioKeepOriginal)
        // Size, frame rate and data rate can only change when the video is encoded.
        if (state.studioKeepOriginal && fix.adaptation.let { it.size != null || it.fps != null || it.lighter }) {
            onEvent(BridgeUiEvent.StudioKeepOriginalChanged(false))
        }
        val fixed = fixedTrimWindow(video, fix, _uiState.value.activeEdit)
        changePlan(fixed, shownMs = mainFrameMs(fixed))
    }

    private fun clearStudioVideo() {
        previewExtractJob?.cancel()
        motionJob?.cancel()
        filmstripJob?.cancel()
        waveformJob?.cancel()
        stopSearch()
        stopPreview()
        playbackClips = emptyMap()
        stepJob?.cancel()
        isHeld = false
        undoSteps.reset()
        showSteps()
        _uiState.update {
            it.copy(
                studioVideo = null,
                studioPlan = null,
                studioCoverPreview = null,
                studioEdit = ClipEdit(),
                studioPanel = 0,
                studioCollageStills = emptyMap(),
                isLoadingPreview = false,
                studioCreatedResult = null,
                studioError = null,
                studioTool = StudioTool.TIMELINE,
                studioFilmstrip = emptyList(),
                studioWaveform = emptyList(),
                studioMotion = null,
                studioRepeats = emptyList(),
            )
        }
    }

    /** Reads the main frame and the pictures of the added videos at the same moment. */
    private fun refreshStills(debounceMs: Long) {
        previewExtractJob?.cancel()
        previewExtractJob = viewModelScope.launch {
            if (debounceMs > 0L) {
                delay(debounceMs)
            }
            val state = _uiState.value
            val video = state.studioVideo ?: return@launch
            val plan = state.studioPlan ?: return@launch
            val edit = state.activeEdit
            _uiState.update { it.copy(isLoadingPreview = true) }
            val mainCustom = if (edit.isCollage) edit.panels.firstOrNull()?.coverSec else null
            val main = if (mainCustom != null) {
                val atUs = (mainCustom.coerceIn(0.0, video.durationMs / 1000.0) * 1_000_000.0).toLong()
                readStill(video.uriString, atUs, exact = true)
            } else if (edit.direction == Playback.FORWARD) {
                readStill(video.uriString, plan.keyframeMs * 1000L, exact = state.willEncode)
            } else {
                val coverUs = withContext(Dispatchers.IO) {
                    runCatching { ClipFrames(appContext, video, plan, edit, state.studioRepeats).coverUs }
                }.getOrDefault(mainFrameMs(plan) * 1000L)
                readStill(video.uriString, coverUs, exact = false)
            }
            _uiState.update { it.copy(studioCoverPreview = main ?: it.studioCoverPreview) }
            edit.collageVideos.forEachIndexed { idx, added ->
                val custom = edit.panels.getOrNull(idx + 1)?.coverSec
                val atUs = if (custom != null) {
                    (custom.coerceIn(0.0, added.durationMs / 1000.0) * 1_000_000.0).toLong()
                } else {
                    plan.keyframeOffsetMs % added.durationMs * 1000L
                }
                val still = readStill(added.uriString, atUs, exact = true) ?: return@forEachIndexed
                _uiState.update { it.copy(studioCollageStills = it.studioCollageStills + (added.uriString to still)) }
            }
            _uiState.update { it.copy(isLoadingPreview = false) }
        }
    }

    /** [exact] reads the frame on screen at that moment, which is the one a render uses, not the closest one. */
    private suspend fun readStill(uriString: String, atUs: Long, exact: Boolean): Bitmap? {
        val uri = Uri.parse(uriString)
        val timeUs = if (exact) {
            withContext(Dispatchers.IO) { runCatching { frameOnScreenUs(appContext, uri, atUs) }.getOrDefault(atUs) }
        } else {
            atUs
        }
        return VideoMotionPhotoCreator.extractCoverFrame(appContext, uri, timeUs, maxDimension = 960)
    }

    private fun changeEdit(change: (ClipEdit) -> ClipEdit) {
        val before = _uiState.value
        val video = before.studioVideo ?: return
        if (before.isCreating || before.studioKeepOriginal) return
        val changed = limited(change(before.studioEdit), video)
        if (changed == before.studioEdit) return
        stopPreview()
        val framingChanged = changed.framing != before.studioEdit.framing ||
            changed.panels != before.studioEdit.panels ||
            changed.collageVideos != before.studioEdit.collageVideos ||
            changed.layout != before.studioEdit.layout ||
            changed.blurredBackground != before.studioEdit.blurredBackground
        _uiState.update {
            it.copy(
                studioEdit = changed,
                studioPanel = it.studioPanel.coerceAtMost(changed.collageVideos.size),
                studioCreatedResult = null,
                studioPreviewMode = if (framingChanged) StudioPreviewMode.LOCK_SCREEN else it.studioPreviewMode,
            )
        }
        shortenClip()
        val coverChanged = changed.panels.map { it.coverSec } != before.studioEdit.panels.map { it.coverSec }
        if (changed.isEdited != before.studioEdit.isEdited || changed.direction != before.studioEdit.direction ||
            changed.collageVideos != before.studioEdit.collageVideos || coverChanged) {
            refreshStills(debounceMs = if (coverChanged) 60L else 0L)
        }
        keepStepSoon()
    }

    /** Every turn is a step of its own for Undo, however quickly they follow. */
    private fun turnVideo(change: (ClipEdit) -> ClipEdit) {
        if (isHeld || isScrubbing) return
        keepStep() // a change that is still waiting
        changeEdit(change)
        keepStep()
    }

    /** Keeps every size and position within its limits, also after the layout or a video changed. */
    private fun limited(edit: ClipEdit, video: StudioVideoInfo): ClipEdit {
        fun limit(framing: PanelFraming, one: StudioVideoInfo, panel: PixelRect) = limitedFraming(
            framing, one.displayWidth.toDouble(), one.displayHeight.toDouble(), panel.width, panel.height, edit.isCollage,
        )
        val rects = edit.panelRects()
        val videos = edit.shownVideos(video)
        if (!edit.isCollage) {
            return edit.copy(framing = limit(edit.framing, videos[0], rects[0]))
        }
        return edit.copy(
            panels = edit.panels.mapIndexed { index, framing ->
                if (index < videos.size) limit(framing, videos[index], rects[index]) else PanelFraming()
            },
        )
    }

    /** The video that the buttons and fingers change. */
    private fun editedPanel(edit: ClipEdit) = if (edit.isCollage) _uiState.value.studioPanel else 0

    private fun movePicture(event: BridgeUiEvent.StudioPictureMoved) = changeEdit { edit ->
        val panel = editedPanel(edit)
        val old = edit.framingOf(panel)
        edit.withFraming(
            panel, old.copy(zoom = old.zoom * event.zoom, offsetX = old.offsetX + event.x, offsetY = old.offsetY + event.y),
        )
    }

    private fun addCollageVideo(uriString: String) {
        stopPreview()
        viewModelScope.launch {
            try {
                val info = VideoMotionPhotoCreator.probeVideo(appContext, Uri.parse(uriString))
                if (info.width <= 0 || info.height <= 0) throw IOException("no picture size")
                if (_uiState.value.studioEdit.collageVideos.size >= ClipEdit.MAX_VIDEOS - 1) return@launch
                // The framing of a single video does not carry over: every panel starts filled.
                changeEdit { edit -> edit.copy(framing = PanelFraming(), collageVideos = edit.collageVideos + info) }
                _uiState.update { it.copy(studioPanel = it.studioEdit.collageVideos.size, studioError = null) }
            } catch (e: Exception) {
                showStudioError(appContext.getString(R.string.studio_error_probe, e.message ?: e.javaClass.simpleName))
            }
        }
    }

    private fun removeCollageVideo(panel: Int) {
        stopPreview()
        changeEdit { edit ->
            edit.copy(
                collageVideos = edit.collageVideos.filterIndexed { index, _ -> index != panel - 1 },
                panels = edit.panels.filterIndexed { index, _ -> index != panel } + PanelFraming(),
            )
        }
        _uiState.update { it.copy(studioPanel = 0) }
    }

    private fun stopPreview() {
        playbackJob?.cancel()
        _uiState.update { it.copy(studioPlayback = null, isLoadingPlayback = false) }
    }

    /** Decodes the way up to the main frame, unless it is still there from the last time, and plays it. */
    private fun playPreview() {
        stopPreview()
        val state = _uiState.value
        val video = state.studioVideo ?: return
        val plan = state.studioPlan ?: return
        val isLockScreen = state.studioPreviewMode == StudioPreviewMode.LOCK_SCREEN
        val inCollage = isLockScreen && state.activeEdit.isCollage
        if (state.isCreating) return
        playbackJob = viewModelScope.launch {
            _uiState.update { it.copy(isLoadingPlayback = true) }
            try {
                val longSide = if (inCollage) 400 else 560
                val edit = state.activeEdit
                val isReordered = edit.direction != Playback.FORWARD
                val coverUs = plan.keyframeOffsetMs * 1000L + 1000L
                val clips = edit.shownVideos(video).take(if (inCollage) ClipEdit.MAX_VIDEOS else 1).mapIndexed { index, one ->
                    // A panel with its own rest frame begins where the export begins, and its video goes round.
                    val videoSec = maxOf(0.1, one.durationMs / 1000.0)
                    val rest = if (inCollage) edit.panels.getOrNull(index)?.coverSec else null
                    val offset = rest?.let { panelStartOffset(it, plan.keyframeOffsetSec, videoSec) }
                    val startUs = if (index == 0 && rest == null) plan.startMs * 1000L else 0L
                    val endUs = when {
                        offset != null -> one.durationMs * 1000L
                        index == 0 -> startUs + coverUs
                        else -> minOf(coverUs, one.durationMs * 1000L)
                    }
                    val backdrops = isLockScreen && !inCollage
                    val order = if (isReordered) "${edit.direction} ${plan.clipDurationMs} ${state.studioRepeats}" else ""
                    val key = "${one.uriString} $startUs $endUs $longSide $backdrops ${one.turn} $order $offset ${plan.keyframeOffsetMs}"
                    key to (playbackClips[key] ?: withContext(Dispatchers.Default) {
                        val stored: List<Long>
                        val shown: List<Pair<Int, Double>>
                        if (isReordered) {
                            // The curve is played by the preview itself, so only the order of the frames counts here.
                            val clip = ClipFrames(appContext, one, plan, edit, state.studioRepeats)
                            stored = clip.usedUs
                            shown = clip.output.order.zip(clip.output.sources).take(clip.output.coverPlace + 1)
                        } else {
                            stored = frameTimesUs(appContext, Uri.parse(one.uriString), startUs, endUs)
                            val times = stored.map { time -> maxOf(0L, time - startUs) / 1e6 }
                            shown = if (offset == null) {
                                times.withIndex().map { it.index to it.value }
                            } else {
                                times.withIndex().map { it.index to (it.value - offset).mod(videoSec) }
                                    .filter { it.second <= coverUs / 1e6 }.sortedBy { it.second }
                            }
                        }
                        PreviewLoader.load(appContext, one, stored, shown, longSide, backdrops) { ensureActive() }
                    })
                }
                playbackClips = clips.toMap()
                playbackId += 1
                _uiState.update {
                    it.copy(isLoadingPlayback = false, studioPlayback = StudioPlayback(playbackId, clips.map { clip -> clip.second }))
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _uiState.update { it.copy(isLoadingPlayback = false) }
                showStudioError(appContext.getString(R.string.studio_error_preview))
            }
        }
    }

    private fun createStudioMotionPhoto() {
        val state = _uiState.value
        val video = state.studioVideo ?: return
        val plan = state.studioPlan ?: return
        if (state.isCreating || state.isBatchSaving || batchJob?.isActive == true || plan.clipDurationMs <= 0L) return
        stopPreview()
        val search = bestMomentJob
        stopSearch()
        val edit = state.activeEdit
        _uiState.update {
            it.copy(
                isCreating = true,
                creationStatus = appContext.getString(creationText(state.willEncode)),
                creationProgress = 0.05f,
                studioError = null,
                studioCreatedResult = null,
            )
        }
        viewModelScope.launch {
            val output = File(appContext.cacheDir, "studio-motion-${UUID.randomUUID()}.jpg")
            try {
                search?.join()
                val photo = journal.during(this) {
                    VideoMotionPhotoCreator.makePhoto(
                        context = appContext,
                        uri = Uri.parse(video.uriString),
                        videoInfo = video,
                        plan = plan,
                        output = output,
                        edit = edit,
                        keepOriginal = state.studioKeepOriginal,
                        removeSound = state.studioRemoveSound,
                        keepInfo = state.studioKeepInfo,
                        onStart = { isEncoded ->
                            _uiState.update { it.copy(creationStatus = appContext.getString(creationText(isEncoded))) }
                        },
                        onStepProgress = { share ->
                            journal.reached(share)
                            _uiState.update { it.copy(creationProgress = share) }
                        },
                    )
                }
                _uiState.update { it.copy(creationProgress = 0.92f, creationStatus = appContext.getString(R.string.create_saving)) }
                val result = VideoMotionPhotoCreator.savePhoto(photo, mediaRepository, historyStore)
                val updatedHistory = historyStore.loadAll()
                _uiState.update {
                    it.copy(isCreating = false, studioCreatedResult = result, recentItems = updatedHistory)
                }
            } catch (e: Exception) {
                _uiState.update { it.copy(isCreating = false) }
                showStudioError(appContext.getString(R.string.studio_error_create, e.message ?: e.javaClass.simpleName))
            } finally {
                output.delete()
            }
        }
    }

    private fun creationText(isEncoded: Boolean) = if (isEncoded) R.string.create_encoding else R.string.create_copying

    private fun openScanner(purpose: ScanPurpose) {
        if (purpose == ScanPurpose.SEND_MEDIA && _uiState.value.selectedMedia == null) {
            showError(appContext.getString(R.string.error_no_file_selected))
            return
        }
        _uiState.update { it.copy(activeScanPurpose = purpose, transferNotice = null) }
    }

    private fun handleScannedQr(rawContent: String) {
        val purpose = _uiState.value.activeScanPurpose ?: return
        // Such a code is clear by itself, whichever button opened the camera.
        if (isP2pCode(rawContent.trim())) {
            _uiState.update { it.copy(activeScanPurpose = null) }
            receiveAnywhere(rawContent)
            return
        }
        _uiState.update { it.copy(activeScanPurpose = null, manualUrl = rawContent.trim()) }
        when (purpose) {
            ScanPurpose.RECEIVE_MOTION_PHOTO -> receiveFromUrl(rawContent)
            ScanPurpose.SEND_MEDIA -> sendToUrl(rawContent)
            ScanPurpose.RECEIVE_ANYWHERE -> showError(anywhereProblem("invalid_code"))
        }
    }

    private fun inspectPickedMediaForSend(uriString: String, switchToTransfer: Boolean) {
        viewModelScope.launch {
            if (switchToTransfer) startTransfer()
            try {
                val media = mediaRepository.inspectMedia(uriString)
                _uiState.update { it.copy(selectedMedia = media) }
                if (switchToTransfer) finishTransfer()
            } catch (e: Exception) {
                if (switchToTransfer) failTransfer(e)
            }
        }
    }

    /** Reads the file, then sends it to the pasted link or opens the scanner for the other device's code. */
    private fun prepareSend(uriString: String, toLink: Boolean) {
        viewModelScope.launch {
            startTransfer()
            try {
                val media = mediaRepository.inspectMedia(uriString)
                _uiState.update { it.copy(selectedMedia = media) }
                finishTransfer()
                if (toLink) sendToUrl(_uiState.value.manualUrl) else openScanner(ScanPurpose.SEND_MEDIA)
            } catch (e: Exception) {
                failTransfer(e)
            }
        }
    }

    private fun startTransfer(status: String? = null, progress: Float? = null) = _uiState.update {
        it.copy(
            selectedTab = BridgeTab.TRANSFER,
            isTransferring = true,
            transferStatus = status,
            transferProgress = progress,
            transferNotice = null,
        )
    }

    private fun finishTransfer(notice: TransferNotice? = null) = _uiState.update {
        it.copy(isTransferring = false, transferStatus = null, transferProgress = null, transferNotice = notice)
    }

    private fun failTransfer(e: Exception) = finishTransfer(
        TransferNotice(appContext.getString(R.string.error_transfer, e.message ?: e.javaClass.simpleName), isError = true),
    )

    private fun receiveFromUrl(rawUrl: String) {
        val normalized = TransferProtocol.normalizeBaseUrl(rawUrl)
        if (normalized == null) {
            showError(appContext.getString(R.string.error_invalid_url))
            return
        }

        viewModelScope.launch {
            startTransfer(appContext.getString(R.string.status_downloading), progress = 0f)
            var tempFile: File? = null
            try {
                val downloaded = transferClient.downloadMotionPhoto(
                    scannedUrl = normalized,
                    cacheDir = appContext.cacheDir,
                    onProgress = { pct ->
                        _uiState.update { it.copy(transferProgress = pct) }
                    },
                )
                tempFile = downloaded.tempFile

                _uiState.update {
                    it.copy(
                        transferStatus = appContext.getString(R.string.status_saving_gallery),
                        transferProgress = null,
                    )
                }
                val saved = mediaRepository.saveMotionPhotoToGallery(
                    sourceFile = downloaded.tempFile,
                    suggestedFilename = downloaded.suggestedFilename,
                )
                val updatedHistory = recordReceivedHistory(downloaded.tempFile, saved)
                val savedMsg = appContext.getString(
                    R.string.status_saved_gallery,
                    "${saved.relativePath}/${saved.displayName}",
                    TransferProtocol.formatByteSize(saved.sizeBytes),
                )
                _uiState.update { it.copy(recentItems = updatedHistory) }
                finishTransfer(TransferNotice(savedMsg, isError = false, savedUri = saved.uriString))
            } catch (e: Exception) {
                failTransfer(e)
            } finally {
                tempFile?.delete()
            }
        }
    }

    private fun sendToUrl(rawUrl: String) {
        val media = _uiState.value.selectedMedia
        if (media == null) {
            showError(appContext.getString(R.string.error_no_file_selected))
            return
        }
        val normalized = TransferProtocol.normalizeBaseUrl(rawUrl)
        if (normalized == null) {
            showError(appContext.getString(R.string.error_invalid_url))
            return
        }

        viewModelScope.launch {
            startTransfer(appContext.getString(R.string.status_uploading, media.displayName), progress = 0f)
            var stagingFile: File? = null
            try {
                stagingFile = mediaRepository.copyToTempFile(media.uriString, "send-")
                transferClient.uploadFile(
                    scannedUrl = normalized,
                    file = stagingFile,
                    filename = media.displayName,
                    onProgress = { pct ->
                        _uiState.update { it.copy(transferProgress = pct) }
                    },
                )
                _uiState.update { it.copy(selectedMedia = null) }
                finishTransfer(TransferNotice(appContext.getString(R.string.status_uploaded, media.displayName), isError = false))
            } catch (e: Exception) {
                failTransfer(e)
            } finally {
                stagingFile?.delete()
            }
        }
    }

    private fun startHostSendSession(uriString: String) {
        viewModelScope.launch {
            stopHostServer()
            startTransfer()
            try {
                val endpoints = withContext(Dispatchers.IO) { NetworkUtils.discoverLanEndpoints() }
                if (endpoints.isEmpty()) {
                    showError(appContext.getString(R.string.error_no_network))
                    return@launch
                }

                val media = mediaRepository.inspectMedia(uriString)
                if (!media.isVerifiedMotionPhoto) {
                    showError(appContext.getString(R.string.error_not_motion_photo))
                    return@launch
                }

                val stagingFile = mediaRepository.copyToTempFile(uriString, "host-")
                val shareFilename = TransferProtocol.ensureMotionPhotoFilename(
                    rawName = media.displayName,
                    isMotionPhoto = true,
                    timestampSec = System.currentTimeMillis() / 1000L,
                )
                val title = shareFilename.substringBeforeLast('.')

                val server = LocalHttpServer(
                    mode = LocalHttpServer.Mode.ServeMotionPhoto(
                        file = stagingFile,
                        filename = shareFilename,
                        title = title,
                    ),
                    cacheDir = appContext.cacheDir,
                    onExpired = ::onHostSessionExpired,
                    onDownload = {
                        _uiState.update { state ->
                            val session = state.hostSession ?: return@update state
                            state.copy(
                                hostSession = session.copy(
                                    transferCount = session.transferCount + 1,
                                    lastEventFilename = shareFilename,
                                ),
                            )
                        }
                    },
                )
                val port = withContext(Dispatchers.IO) { server.start() }
                activeServer = server
                hostedTempFile = stagingFile

                val session = HostSessionInfo(
                    mode = HostMode.SEND_MOTION_PHOTO,
                    port = port,
                    token = server.token,
                    endpoints = endpoints,
                    sharedFilename = shareFilename,
                )
                val qrBitmap = withContext(Dispatchers.Default) {
                    QrCodeBitmap.generate(session.shareUrl)
                }
                val preview = historyStore.loadThumbnail(stagingFile)
                _uiState.update {
                    it.copy(
                        isTransferring = false,
                        hostSession = session,
                        hostQrBitmap = qrBitmap,
                        hostPreview = preview,
                        selectedMedia = null,
                    )
                }
            } catch (e: Exception) {
                stopHostServer()
                showError(appContext.getString(R.string.error_server, e.message ?: e.javaClass.simpleName))
            }
        }
    }

    private fun startHostReceiveSession() {
        viewModelScope.launch {
            stopHostServer()
            startTransfer()
            try {
                val endpoints = withContext(Dispatchers.IO) { NetworkUtils.discoverLanEndpoints() }
                if (endpoints.isEmpty()) {
                    showError(appContext.getString(R.string.error_no_network))
                    return@launch
                }

                val server = LocalHttpServer(
                    mode = LocalHttpServer.Mode.ReceiveMotionPhoto,
                    cacheDir = appContext.cacheDir,
                    onExpired = ::onHostSessionExpired,
                    onUploadReceived = { tempFile, filename ->
                        try {
                            val saved = runBlocking {
                                mediaRepository.saveMotionPhotoToGallery(tempFile, filename)
                            }
                            val updatedHistory = runBlocking {
                                recordReceivedHistory(tempFile, saved)
                            }
                            val preview = runBlocking { historyStore.loadThumbnail(tempFile) }
                            _uiState.update { state ->
                                val session = state.hostSession ?: return@update state
                                state.copy(
                                    recentItems = updatedHistory,
                                    hostPreview = preview,
                                    hostSession = session.copy(
                                        transferCount = session.transferCount + 1,
                                        lastEventFilename = saved.displayName,
                                        lastUploadFailed = false,
                                    ),
                                    transferNotice = TransferNotice(
                                        appContext.getString(
                                            R.string.status_saved_gallery,
                                            "${saved.relativePath}/${saved.displayName}",
                                            TransferProtocol.formatByteSize(saved.sizeBytes),
                                        ),
                                        isError = false,
                                        savedUri = saved.uriString,
                                    ),
                                )
                            }
                            true to "Saved ${saved.displayName}"
                        } catch (e: Exception) {
                            _uiState.update { it.copy(hostSession = it.hostSession?.copy(lastUploadFailed = true)) }
                            false to (e.message ?: "Failed to save to gallery")
                        }
                    },
                )
                val port = withContext(Dispatchers.IO) { server.start() }
                activeServer = server

                val session = HostSessionInfo(
                    mode = HostMode.RECEIVE_MOTION_PHOTO,
                    port = port,
                    token = server.token,
                    endpoints = endpoints,
                )
                val qrBitmap = withContext(Dispatchers.Default) {
                    QrCodeBitmap.generate(session.shareUrl)
                }
                _uiState.update {
                    it.copy(
                        isTransferring = false,
                        hostSession = session,
                        hostQrBitmap = qrBitmap,
                    )
                }
            } catch (e: Exception) {
                stopHostServer()
                showError(appContext.getString(R.string.error_server, e.message ?: e.javaClass.simpleName))
            }
        }
    }

    // Any network

    private fun beginAnywhere() {
        stopHostServer()
        stopAnywhere()
        sentCount = null
        arrivals.clear()
        _uiState.update {
            it.copy(
                selectedTab = BridgeTab.TRANSFER, transferPeer = TransferPeer.ANYWHERE,
                anywhere = AnywhereStep.Preparing, transferNotice = null,
            )
        }
    }

    private fun sendAnywhere(uriStrings: List<String>) {
        beginAnywhere()
        val receiver = anywhereReceiver
        anywhereJob = viewModelScope.launch {
            try {
                val picked = uriStrings.map { mediaRepository.inspectMedia(it) }
                picked.singleOrNull()?.let { one -> _uiState.update { it.copy(selectedMedia = one) } }
                val all = picked.ifEmpty { listOfNotNull(_uiState.value.selectedMedia) }
                if (all.isEmpty()) throw IOException(appContext.getString(R.string.error_no_file_selected))
                if (all.size > p2pMaxItems().toInt()) throw IOException(anywhereProblem("too_large"))
                val items = all.mapIndexed { number, media -> itemToSend(number, media) }
                ensureActive()
                sentCount = items.size
                anywhere.send(items, receiver)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                endAnywhere(TransferNotice(e.message ?: anywhereProblem("unreadable"), isError = true))
            }
        }
    }

    private suspend fun itemToSend(number: Int, media: PickedMedia): P2pItem {
        val kind = when {
            media.isVerifiedMotionPhoto -> P2pKind.MOTION_PHOTO
            media.isVideo -> P2pKind.VIDEO
            else -> throw IOException("${media.displayName}: ${anywhereProblem("unsupported")}")
        }
        // The core goes by the ending of the name.
        val ending = if (kind == P2pKind.VIDEO) media.displayName.substringAfterLast('.', "mp4") else "jpg"
        val file = File(sentDir.apply { mkdirs() }, "$number.$ending")
        if (!mediaRepository.copyToTempFile(media.uriString, "anywhere-").renameTo(file)) throw IOException(anywhereProblem("storage"))
        return P2pItem(media.displayName.substringBeforeLast('.'), listOf(P2pOffer(kind, listOf(file.path))))
    }

    private fun receiveAnywhere(code: String) {
        beginAnywhere()
        anywhere.receive(code, receivedDir.apply { mkdirs() })
    }

    /** Called on a thread of the core. */
    private fun onAnywhereEvent(event: P2pEvent) {
        fun show(step: AnywhereStep) = _uiState.update { it.copy(anywhere = step) }
        when (event) {
            is P2pEvent.Waiting -> show(AnywhereStep.Code(event.ticket, QrCodeBitmap.generate(event.ticket)))
            is P2pEvent.WaitingFor -> show(AnywhereStep.WaitingFor(event.deviceName))
            is P2pEvent.WaitingForAccept -> show(AnywhereStep.WaitingForAccept(event.deviceName))
            is P2pEvent.PairingRequest -> show(AnywhereStep.Compare(event.deviceName, event.digits))
            is P2pEvent.WaitingForSender -> show(AnywhereStep.Waiting(event.digits))
            is P2pEvent.Transferring -> show(moving(event))
            is P2pEvent.Arrived -> arrivals += event
            is P2pEvent.Completed -> anywhereJob = viewModelScope.launch { finishAnywhere(null) }
            is P2pEvent.Failed -> anywhereJob = viewModelScope.launch { finishAnywhere(anywhereProblem(event.code)) }
            P2pEvent.Cancelled -> endAnywhere(null)
            is P2pEvent.Incoming -> Unit
        }
    }

    private fun moving(event: P2pEvent.Transferring) = AnywhereStep.Moving(
        share = event.bytesDone.toFloat() / maxOf(event.bytesTotal.toFloat(), 1f),
        item = event.item.toInt(), count = event.count.toInt(), isRelayed = event.link == P2pLink.RELAY,
    )

    /** Saves what has arrived, also when [problem] stopped the rest. */
    private suspend fun finishAnywhere(problem: String?) {
        val got = arrivals.toList()
        arrivals.clear()
        val sent = sentCount
        if (got.isEmpty()) {
            if (problem == null) _uiState.update { it.copy(selectedMedia = null) }
            val text = problem ?: if (sent == 1) appContext.getString(R.string.anywhere_sent) else appContext.getString(R.string.anywhere_sent_many, sent ?: 0)
            endAnywhere(TransferNotice(text, isError = problem != null))
            return
        }
        val only = got.singleOrNull()
        if (only != null && only.kind == P2pKind.VIDEO) {
            // The Studio reads it from there until the app starts again.
            endAnywhere(TransferNotice(appContext.getString(R.string.anywhere_opened_video, only.title), isError = false))
            loadStudioVideo(Uri.fromFile(File(only.paths[0])).toString())
            return
        }
        val (saved, failure) = saveArrived(got)
        endAnywhere(TransferNotice(savedText(saved, problem ?: failure), isError = (problem ?: failure) != null, savedUri = saved.lastOrNull()?.uriString))
    }

    /** One after the other. One that cannot be saved does not stop the others. */
    private suspend fun saveArrived(got: List<P2pEvent.Arrived>): Pair<List<SavedMedia>, String?> {
        val saved = mutableListOf<SavedMedia>()
        var failure: String? = null
        for (one in got) {
            val file = File(one.paths[0])
            try {
                saved += if (one.kind == P2pKind.VIDEO) {
                    val type = if (file.extension == "mov") "video/quicktime" else "video/mp4"
                    mediaRepository.saveNewFile(file, "${one.title}.${file.extension}", type)
                } else {
                    mediaRepository.saveMotionPhotoToGallery(file, "${one.title}.jpg").also { photo ->
                        val history = recordReceivedHistory(file, photo)
                        _uiState.update { it.copy(recentItems = history) }
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                failure = appContext.getString(R.string.error_transfer, e.message ?: e.javaClass.simpleName)
            } finally {
                file.parentFile?.deleteRecursively()
            }
        }
        return saved to failure
    }

    private fun savedText(saved: List<SavedMedia>, problem: String?): String = when {
        problem != null && saved.isEmpty() -> problem
        problem != null -> appContext.getString(R.string.anywhere_saved_some, saved.size, problem)
        saved.size == 1 -> appContext.getString(
            R.string.status_saved_gallery, "${saved[0].relativePath}/${saved[0].displayName}", TransferProtocol.formatByteSize(saved[0].sizeBytes),
        )
        else -> appContext.getString(R.string.anywhere_saved_many, saved.size)
    }

    /** A remembered device calls. Called on a thread of the core. */
    private fun onAnywhereCall(event: P2pEvent) {
        fun show(call: AnywhereCall?) = _uiState.update { it.copy(anywhereCall = call) }
        when (event) {
            is P2pEvent.WaitingForSender -> show(AnywhereCall.Digits(event.digits))
            is P2pEvent.Incoming -> show(AnywhereCall.Question(event.deviceName, event.title, event.count.toInt()))
            // What arrives without a question must not get in the way.
            is P2pEvent.Transferring -> _uiState.update { if (it.anywhereCall == null) it else it.copy(anywhereCall = AnywhereCall.Moving(moving(event))) }
            is P2pEvent.Arrived -> called += event
            is P2pEvent.Completed -> endCall(null)
            // "No" was said here, or nobody saw the question.
            is P2pEvent.Failed -> endCall(anywhereProblem(event.code).takeIf { _uiState.value.anywhereCall != null && event.code != "declined" })
            P2pEvent.Cancelled -> endCall(null)
            else -> Unit
        }
    }

    private fun endCall(problem: String?) {
        val got = called.toList()
        called.clear()
        viewModelScope.launch {
            val (saved, failure) = saveArrived(got)
            val news = if (got.isEmpty() && problem == null) null else savedText(saved, problem ?: failure)
            _uiState.update { it.copy(anywhereCall = null, anywhereNews = news, rememberedDevices = anywhere.devices()) }
            closeInboxWhenIdle()
        }
    }

    private fun closeInboxWhenIdle() {
        if (!isVisible && _uiState.value.anywhereCall == null) anywhere.closeInbox()
    }

    private fun endAnywhere(notice: TransferNotice?) {
        sentDir.deleteRecursively()
        _uiState.update { it.copy(anywhere = null, transferNotice = notice, rememberedDevices = anywhere.devices()) }
    }

    private fun stopAnywhere() {
        anywhereJob?.cancel()
        anywhere.stop()
        endAnywhere(null)
    }

    /** Every `Problem` of `livephoto-p2p`. */
    private fun anywhereProblem(code: String): String = appContext.getString(
        when (code) {
            "invalid_code" -> R.string.p2p_invalid_code
            "offline" -> R.string.p2p_offline
            "unreachable" -> R.string.p2p_unreachable
            "expired" -> R.string.p2p_expired
            "refused" -> R.string.p2p_refused
            "declined" -> R.string.p2p_declined
            "no_answer" -> R.string.p2p_no_answer
            "unsupported" -> R.string.p2p_unsupported
            "unreadable" -> R.string.p2p_unreadable
            "too_large" -> R.string.p2p_too_large
            "storage" -> R.string.p2p_storage
            "damaged" -> R.string.p2p_damaged
            "absent" -> R.string.p2p_absent
            else -> R.string.p2p_interrupted
        },
    )

    private suspend fun recordReceivedHistory(
        sourceFile: File,
        saved: SavedMedia,
    ): List<RecentHistoryItem> = withContext(Dispatchers.IO) {
        val id = UUID.randomUUID().toString()
        val localCopy = runCatching {
            historyStore.saveLocalCopyFromFile(id, saved.displayName, sourceFile)
        }.getOrNull()
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        runCatching { BitmapFactory.decodeFile(sourceFile.absolutePath, bounds) }
        val hasSeft = runCatching {
            if (sourceFile.length() >= 8L) {
                val tail = ByteArray(4)
                RandomAccessFile(sourceFile, "r").use { raf ->
                    raf.seek(raf.length() - 4L)
                    raf.readFully(tail)
                }
                String(tail, StandardCharsets.US_ASCII) == "SEFT"
            } else {
                false
            }
        }.getOrDefault(false)

        val item = RecentHistoryItem(
            id = id,
            createdAtEpochMs = System.currentTimeMillis(),
            filename = saved.displayName,
            contentUri = saved.uriString,
            localCopyPath = localCopy?.absolutePath,
            width = bounds.outWidth.coerceAtLeast(0),
            height = bounds.outHeight.coerceAtLeast(0),
            durationMs = 0L,
            fileSizeBytes = saved.sizeBytes,
            source = RecentItemSource.RECEIVED_FROM_REMOTE,
            hasSamsungSeft = hasSeft,
            readinessScore = if (hasSeft) 100 else 85,
            passVerdict = if (hasSeft) Verdict.PASS else Verdict.RISK,
        )
        historyStore.addItem(item)
    }

    private fun deleteRecentItem(id: String) {
        viewModelScope.launch {
            val updated = historyStore.removeItem(id)
            _uiState.update { it.copy(recentItems = updated) }
        }
    }

    private fun resolveShareableUri(localCopyPath: String?, contentUri: String): String {
        if (!localCopyPath.isNullOrBlank()) {
            val file = File(localCopyPath)
            if (file.isFile && file.length() > 0L) {
                return Uri.fromFile(file).toString()
            }
        }
        return contentUri
    }

    private fun selectHostEndpoint(index: Int) {
        val current = _uiState.value.hostSession ?: return
        val clamped = index.coerceIn(0, (current.endpoints.size - 1).coerceAtLeast(0))
        val updated = current.copy(selectedEndpointIndex = clamped)
        viewModelScope.launch {
            val qrBitmap = withContext(Dispatchers.Default) {
                QrCodeBitmap.generate(updated.shareUrl)
            }
            _uiState.update { it.copy(hostSession = updated, hostQrBitmap = qrBitmap) }
        }
    }

    private fun onHostSessionExpired() {
        viewModelScope.launch {
            stopHostServer()
            showError(appContext.getString(R.string.status_host_expired))
        }
    }

    private fun stopHostServer() {
        activeServer?.stop()
        activeServer = null
        hostedTempFile?.delete()
        hostedTempFile = null
        _uiState.update { it.copy(hostSession = null, hostQrBitmap = null, hostPreview = null) }
    }

    private fun showError(message: String) {
        finishTransfer(TransferNotice(message, isError = true))
    }

    private fun showStudioError(message: String) {
        _uiState.update { it.copy(studioError = message) }
    }

    override fun onCleared() {
        super.onCleared()
        previewExtractJob?.cancel()
        anywhere.stop()
        anywhere.closeInbox()
        appContext.getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(networkWatch)
        activeServer?.stop()
        activeServer = null
        hostedTempFile?.delete()
        hostedTempFile = null
    }
}
