package com.livephotostudio.bridge.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.data.MediaStoreRepository
import com.livephotostudio.bridge.data.RecentHistoryStore
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.HostMode
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.MediaRepository
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.domain.PanelFraming
import com.livephotostudio.bridge.domain.PixelRect
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.RecentItemSource
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.domain.TransferSubTab
import com.livephotostudio.bridge.domain.clampTrimWindow
import com.livephotostudio.bridge.domain.fitZoom
import com.livephotostudio.bridge.domain.limitFraming
import com.livephotostudio.bridge.domain.recommendedTrimWindow
import com.livephotostudio.bridge.media.PreviewClip
import com.livephotostudio.bridge.media.PreviewLoader
import com.livephotostudio.bridge.media.VideoMotionPhotoCreator
import com.livephotostudio.bridge.media.frameOnScreenUs
import com.livephotostudio.bridge.network.LocalHttpServer
import com.livephotostudio.bridge.network.NetworkUtils
import com.livephotostudio.bridge.network.TransferClient
import com.livephotostudio.bridge.qr.QrCodeBitmap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.nio.charset.StandardCharsets
import java.util.Locale
import java.util.UUID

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
    private var playbackJob: Job? = null
    private var playbackId = 0
    private var playbackClips: Map<String, PreviewClip> = emptyMap()

    init {
        viewModelScope.launch {
            val items = historyStore.loadAll()
            _uiState.update { it.copy(recentItems = items) }
        }
    }

    suspend fun loadRecentThumbnail(item: RecentHistoryItem): Bitmap? =
        historyStore.loadThumbnail(item)

    fun onEvent(event: BridgeUiEvent) {
        when (event) {
            is BridgeUiEvent.SelectTab -> _uiState.update { it.copy(selectedTab = event.tab) }
            is BridgeUiEvent.SelectTransferSubTab -> _uiState.update {
                it.copy(transferSubTab = event.subTab)
            }

            is BridgeUiEvent.IncomingSharedMedia -> handleIncomingSharedMedia(
                uriString = event.uriString,
                mimeTypeHint = event.mimeTypeHint,
            )

            // Studio events
            is BridgeUiEvent.StudioVideoPicked -> loadStudioVideo(event.uriString)
            is BridgeUiEvent.StudioEditChanged -> {
                changeEdit { event.edit }
                if (event.replay) playPreview()
            }
            is BridgeUiEvent.StudioPictureMoved -> movePicture(event)
            is BridgeUiEvent.StudioPanelSelected -> _uiState.update { it.copy(studioPanel = event.panel) }
            is BridgeUiEvent.StudioCollageVideoPicked -> addCollageVideo(event.uriString, event.panel)
            is BridgeUiEvent.StudioCollageVideoRemoved -> removeCollageVideo(event.panel)
            BridgeUiEvent.StudioPlayClicked -> {
                val state = _uiState.value
                if (state.studioPlayback != null || state.isLoadingPlayback) stopPreview() else playPreview()
            }
            is BridgeUiEvent.StudioPlaybackEnded -> if (event.id == _uiState.value.studioPlayback?.id) stopPreview()
            BridgeUiEvent.StudioLoopClicked -> {
                _uiState.update { it.copy(studioLoop = !it.studioLoop) }
                if (_uiState.value.studioLoop && _uiState.value.studioPlayback == null) playPreview()
            }
            is BridgeUiEvent.StudioStartChanged -> updateStudioStart(event.startMs)
            is BridgeUiEvent.StudioDurationChanged -> updateStudioDuration(event.clipDurationMs)
            is BridgeUiEvent.StudioKeyframeChanged -> updateStudioKeyframe(event.keyframeMs)
            is BridgeUiEvent.StudioDurationAndKeyframeChanged -> updateStudioDurationAndKeyframe(
                clipDurationMs = event.clipDurationMs,
                keyframeMs = event.keyframeMs,
            )
            BridgeUiEvent.StudioApplyRecommended -> applyStudioRecommended()
            BridgeUiEvent.StudioCreateMotionPhoto -> createStudioMotionPhoto()
            BridgeUiEvent.StudioClearVideo -> clearStudioVideo()

            // Transfer events
            is BridgeUiEvent.OpenScanner -> openScanner(event.purpose)
            BridgeUiEvent.CloseScanner -> _uiState.update { it.copy(activeScanPurpose = null) }
            is BridgeUiEvent.QrScanned -> handleScannedQr(event.rawContent)
            is BridgeUiEvent.MediaPickedForSend -> inspectPickedMediaForSend(
                uriString = event.uriString,
                fromShareSheet = event.fromShareSheet,
                switchToTransfer = true,
            )

            is BridgeUiEvent.MediaPickedForHost -> startHostSendSession(event.uriString)
            is BridgeUiEvent.ManualUrlChanged -> _uiState.update { it.copy(manualUrl = event.value) }
            BridgeUiEvent.ManualReceiveClicked -> receiveFromUrl(_uiState.value.manualUrl)
            BridgeUiEvent.ManualSendClicked -> sendToUrl(_uiState.value.manualUrl)
            BridgeUiEvent.StartHostReceive -> startHostReceiveSession()
            is BridgeUiEvent.SelectHostEndpoint -> selectHostEndpoint(event.index)
            BridgeUiEvent.StopHostSession -> stopHostServer()

            // Cross-tab & Recent actions
            is BridgeUiEvent.HostExistingMotionPhoto -> {
                val uri = resolveShareableUri(event.localCopyPath, event.contentUri)
                startHostSendSession(uri)
            }

            is BridgeUiEvent.ScanSendExistingMotionPhoto -> {
                val uri = resolveShareableUri(event.localCopyPath, event.contentUri)
                prepareAndScanSend(uri)
            }

            is BridgeUiEvent.DeleteRecentItem -> deleteRecentItem(event.id)
            BridgeUiEvent.DismissBanner -> _uiState.update { it.copy(banner = null) }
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
                fromShareSheet = true,
                switchToTransfer = false,
            )
        } else {
            inspectPickedMediaForSend(
                uriString = uriString,
                fromShareSheet = true,
                switchToTransfer = true,
            )
        }
    }

    private fun loadStudioVideo(uriString: String) {
        previewExtractJob?.cancel()
        viewModelScope.launch {
            stopPreview()
            _uiState.update {
                it.copy(
                    selectedTab = BridgeTab.STUDIO,
                    isBusy = true,
                    busyLabel = appContext.getString(R.string.studio_status_probing),
                    progress = null,
                    banner = null,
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
                        studioEdit = ClipEdit(),
                        studioPanel = 0,
                        studioCollageStills = emptyMap(),
                        isLoadingPreview = true,
                        isBusy = false,
                        busyLabel = null,
                    )
                }
                refreshStills(debounceMs = 0L)
            } catch (e: Exception) {
                _uiState.update {
                    it.copy(
                        isBusy = false,
                        busyLabel = null,
                        isLoadingPreview = false,
                    )
                }
                showError(
                    appContext.getString(
                        R.string.studio_error_probe_failed,
                        e.message ?: "unreadable video",
                    ),
                )
            }
        }
    }

    private fun updateStudioStart(startMs: Long) {
        stopPreview()
        val video = _uiState.value.studioVideo ?: return
        val current = _uiState.value.studioPlan ?: return
        val desiredKeyframe = startMs + current.keyframeOffsetMs
        val updated = clampTrimWindow(
            durationMs = video.durationMs,
            startMs = startMs,
            clipDurationMs = current.clipDurationMs,
            keyframeMs = desiredKeyframe,
        )
        _uiState.update {
            it.copy(
                studioPlan = updated,
                studioCreatedResult = null,
            )
        }
        if (updated.keyframeMs != current.keyframeMs) {
            refreshStills(debounceMs = 90L)
        }
    }

    private fun updateStudioDuration(clipDurationMs: Long) {
        stopPreview()
        val video = _uiState.value.studioVideo ?: return
        val current = _uiState.value.studioPlan ?: return
        val updated = clampTrimWindow(
            durationMs = video.durationMs,
            startMs = current.startMs,
            clipDurationMs = clipDurationMs,
            keyframeMs = current.keyframeMs,
        )
        _uiState.update {
            it.copy(
                studioPlan = updated,
                studioCreatedResult = null,
            )
        }
        if (updated.keyframeMs != current.keyframeMs) {
            refreshStills(debounceMs = 90L)
        }
    }

    private fun updateStudioKeyframe(keyframeMs: Long) {
        stopPreview()
        val video = _uiState.value.studioVideo ?: return
        val current = _uiState.value.studioPlan ?: return
        val updated = clampTrimWindow(
            durationMs = video.durationMs,
            startMs = current.startMs,
            clipDurationMs = current.clipDurationMs,
            keyframeMs = keyframeMs,
        )
        _uiState.update {
            it.copy(
                studioPlan = updated,
                studioCreatedResult = null,
            )
        }
        if (updated.keyframeMs != current.keyframeMs) {
            refreshStills(debounceMs = 90L)
        }
    }

    private fun updateStudioDurationAndKeyframe(clipDurationMs: Long, keyframeMs: Long) {
        stopPreview()
        val video = _uiState.value.studioVideo ?: return
        val current = _uiState.value.studioPlan ?: return
        val updated = clampTrimWindow(
            durationMs = video.durationMs,
            startMs = current.startMs,
            clipDurationMs = clipDurationMs,
            keyframeMs = keyframeMs,
        )
        _uiState.update {
            it.copy(
                studioPlan = updated,
                studioCreatedResult = null,
            )
        }
        if (updated.keyframeMs != current.keyframeMs) {
            refreshStills(debounceMs = 90L)
        }
    }

    private fun applyStudioRecommended() {
        stopPreview()
        val video = _uiState.value.studioVideo ?: return
        val currentStart = _uiState.value.studioPlan?.startMs ?: 0L
        val updated = recommendedTrimWindow(video.durationMs, startMs = currentStart)
        _uiState.update {
            it.copy(
                studioPlan = updated,
                studioCreatedResult = null,
            )
        }
        refreshStills(debounceMs = 0L)
    }

    private fun clearStudioVideo() {
        previewExtractJob?.cancel()
        stopPreview()
        playbackClips = emptyMap()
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
            val edit = state.studioEdit
            _uiState.update { it.copy(isLoadingPreview = true) }
            val main = readStill(video.uriString, plan.keyframeMs * 1000L, exact = edit.isEdited)
            _uiState.update { it.copy(studioCoverPreview = main ?: it.studioCoverPreview) }
            for (added in edit.collageVideos) {
                val still = readStill(added.uriString, plan.keyframeOffsetMs % added.durationMs * 1000L, exact = true)
                    ?: continue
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
        if (before.isBusy) return
        val changed = limited(change(before.studioEdit), video)
        _uiState.update {
            it.copy(
                studioEdit = changed,
                studioPanel = it.studioPanel.coerceAtMost(changed.collageVideos.size),
                studioCreatedResult = null,
            )
        }
        if (changed.isEdited != before.studioEdit.isEdited || changed.collageVideos != before.studioEdit.collageVideos) {
            refreshStills(debounceMs = 0L)
        }
    }

    /** Keeps every size and position within its limits, also after the layout or a video changed. */
    private fun limited(edit: ClipEdit, video: StudioVideoInfo): ClipEdit {
        fun limit(framing: PanelFraming, one: StudioVideoInfo, panel: PixelRect, minZoom: Double) = limitFraming(
            framing, one.displayWidth.toDouble(), one.displayHeight.toDouble(), panel.width, panel.height, minZoom,
        )
        val rects = edit.panelRects()
        if (!edit.isCollage) {
            return edit.copy(framing = limit(edit.framing, video, rects[0], fitZoom(video) / 2))
        }
        val videos = listOf(video) + edit.collageVideos
        return edit.copy(
            panels = edit.panels.mapIndexed { index, framing ->
                if (index < videos.size) limit(framing, videos[index], rects[index], 1.0) else PanelFraming()
            },
        )
    }

    private fun movePicture(event: BridgeUiEvent.StudioPictureMoved) = changeEdit { edit ->
        val panel = if (edit.isCollage) _uiState.value.studioPanel else 0
        val old = edit.framingOf(panel)
        val moved = PanelFraming(old.zoom * event.zoom, old.offsetX + event.x, old.offsetY + event.y)
        if (edit.isCollage) {
            edit.copy(panels = edit.panels.mapIndexed { index, one -> if (index == panel) moved else one })
        } else {
            edit.copy(framed = true, framing = moved)
        }
    }

    private fun addCollageVideo(uriString: String, panel: Int?) {
        stopPreview()
        viewModelScope.launch {
            try {
                val info = VideoMotionPhotoCreator.probeVideo(appContext, Uri.parse(uriString))
                if (info.width <= 0 || info.height <= 0) throw IOException("no picture size")
                val videos = _uiState.value.studioEdit.collageVideos
                val index = (panel ?: (videos.size + 1)).coerceIn(1, ClipEdit.MAX_VIDEOS - 1)
                changeEdit { edit ->
                    edit.copy(
                        collageVideos = edit.collageVideos.take(index - 1) + info + edit.collageVideos.drop(index),
                        panels = edit.panels.mapIndexed { i, one -> if (i == index) PanelFraming() else one },
                    )
                }
                _uiState.update { it.copy(studioPanel = index.coerceAtMost(it.studioEdit.collageVideos.size)) }
            } catch (e: Exception) {
                showError(appContext.getString(R.string.studio_error_probe_failed, e.message ?: "unreadable video"))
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
        val edit = state.studioEdit
        if (state.isBusy) return
        playbackJob = viewModelScope.launch {
            _uiState.update { it.copy(isLoadingPlayback = true) }
            try {
                val longSide = if (edit.isCollage) 400 else 560
                val coverUs = plan.keyframeOffsetMs * 1000L + 1000L
                val clips = (listOf(video) + edit.collageVideos).mapIndexed { index, one ->
                    val startUs = if (index == 0) plan.startMs * 1000L else 0L
                    val endUs = if (index == 0) startUs + coverUs else minOf(coverUs, one.durationMs * 1000L)
                    val backdrops = !edit.isCollage
                    val key = "${one.uriString} $startUs $endUs $longSide $backdrops"
                    key to (playbackClips[key] ?: withContext(Dispatchers.Default) {
                        PreviewLoader.load(appContext, one, startUs, endUs, longSide, backdrops) { ensureActive() }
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
                showError(appContext.getString(R.string.studio_error_preview))
            }
        }
    }

    private fun createStudioMotionPhoto() {
        stopPreview()
        val video = _uiState.value.studioVideo ?: return
        val plan = _uiState.value.studioPlan ?: return
        if (plan.clipDurationMs <= 0L) {
            showError(appContext.getString(R.string.studio_error_create_failed, "invalid clip range"))
            return
        }

        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    isBusy = true,
                    busyLabel = appContext.getString(
                        if (it.studioEdit.isEdited) R.string.studio_status_rendering else R.string.studio_status_creating,
                    ),
                    progress = 0.08f,
                    banner = null,
                )
            }
            try {
                val result = VideoMotionPhotoCreator.createMotionPhoto(
                    context = appContext,
                    uri = Uri.parse(video.uriString),
                    videoInfo = video,
                    plan = plan,
                    mediaRepository = mediaRepository,
                    historyStore = historyStore,
                    edit = _uiState.value.studioEdit,
                    onStepProgress = { pct ->
                        _uiState.update { it.copy(progress = pct) }
                    },
                )
                val updatedHistory = historyStore.loadAll()
                val msg = appContext.getString(
                    R.string.studio_status_created_ok,
                    "${result.relativePath}/${result.filename}",
                    TransferProtocol.formatByteSize(result.fileSizeBytes),
                )
                _uiState.update {
                    it.copy(
                        isBusy = false,
                        busyLabel = null,
                        progress = null,
                        studioCreatedResult = result,
                        recentItems = updatedHistory,
                        banner = BridgeBanner.Success(msg),
                    )
                }
            } catch (e: Exception) {
                _uiState.update { it.copy(isBusy = false, busyLabel = null, progress = null) }
                showError(
                    appContext.getString(
                        R.string.studio_error_create_failed,
                        e.message ?: "muxer error",
                    ),
                )
            }
        }
    }

    private fun openScanner(purpose: ScanPurpose) {
        if (purpose == ScanPurpose.SEND_MEDIA && _uiState.value.selectedMedia == null) {
            showError(appContext.getString(R.string.error_no_file_selected))
            return
        }
        _uiState.update { it.copy(activeScanPurpose = purpose, banner = null) }
    }

    private fun handleScannedQr(rawContent: String) {
        val purpose = _uiState.value.activeScanPurpose ?: return
        _uiState.update { it.copy(activeScanPurpose = null, manualUrl = rawContent.trim()) }
        when (purpose) {
            ScanPurpose.RECEIVE_MOTION_PHOTO -> receiveFromUrl(rawContent)
            ScanPurpose.SEND_MEDIA -> sendToUrl(rawContent)
        }
    }

    private fun inspectPickedMediaForSend(
        uriString: String,
        fromShareSheet: Boolean,
        switchToTransfer: Boolean,
    ) {
        viewModelScope.launch {
            if (switchToTransfer) {
                _uiState.update {
                    it.copy(
                        selectedTab = BridgeTab.TRANSFER,
                        transferSubTab = TransferSubTab.SCAN,
                        isBusy = true,
                        busyLabel = null,
                        progress = null,
                        banner = null,
                    )
                }
            }
            try {
                val media = mediaRepository.inspectMedia(uriString, fromShareSheet = fromShareSheet)
                _uiState.update { state ->
                    state.copy(
                        selectedMedia = media,
                        isBusy = if (switchToTransfer) false else state.isBusy,
                    )
                }
            } catch (e: Exception) {
                if (switchToTransfer) {
                    _uiState.update { it.copy(isBusy = false) }
                    showError(
                        appContext.getString(
                            R.string.error_transfer_failed,
                            e.message ?: "read error",
                        ),
                    )
                }
            }
        }
    }

    private fun prepareAndScanSend(uriString: String) {
        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    selectedTab = BridgeTab.TRANSFER,
                    transferSubTab = TransferSubTab.SCAN,
                    isBusy = true,
                    busyLabel = null,
                    banner = null,
                )
            }
            try {
                val media = mediaRepository.inspectMedia(uriString, fromShareSheet = false)
                _uiState.update {
                    it.copy(
                        selectedMedia = media,
                        isBusy = false,
                        activeScanPurpose = ScanPurpose.SEND_MEDIA,
                    )
                }
            } catch (e: Exception) {
                _uiState.update { it.copy(isBusy = false) }
                showError(
                    appContext.getString(
                        R.string.error_transfer_failed,
                        e.message ?: "read error",
                    ),
                )
            }
        }
    }

    private fun receiveFromUrl(rawUrl: String) {
        val normalized = TransferProtocol.normalizeBaseUrl(rawUrl)
        if (normalized == null) {
            showError(appContext.getString(R.string.error_invalid_url))
            return
        }

        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    isBusy = true,
                    busyLabel = appContext.getString(R.string.status_downloading),
                    progress = 0f,
                    banner = null,
                )
            }
            var tempFile: File? = null
            try {
                val downloaded = transferClient.downloadMotionPhoto(
                    scannedUrl = normalized,
                    cacheDir = appContext.cacheDir,
                    onProgress = { pct ->
                        _uiState.update { it.copy(progress = pct) }
                    },
                )
                tempFile = downloaded.tempFile

                _uiState.update {
                    it.copy(
                        busyLabel = appContext.getString(R.string.status_saving_gallery),
                        progress = null,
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
                _uiState.update {
                    it.copy(
                        isBusy = false,
                        busyLabel = null,
                        progress = null,
                        lastSavedMedia = saved,
                        recentItems = updatedHistory,
                        banner = BridgeBanner.Success(savedMsg),
                    )
                }
            } catch (e: Exception) {
                _uiState.update { it.copy(isBusy = false, busyLabel = null, progress = null) }
                showError(appContext.getString(R.string.error_transfer_failed, e.message ?: "network error"))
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
            _uiState.update {
                it.copy(
                    isBusy = true,
                    busyLabel = appContext.getString(R.string.status_uploading, media.displayName),
                    progress = 0f,
                    banner = null,
                )
            }
            var stagingFile: File? = null
            try {
                stagingFile = mediaRepository.copyToTempFile(media.uriString, "send-")
                transferClient.uploadFile(
                    scannedUrl = normalized,
                    file = stagingFile,
                    filename = media.displayName,
                    onProgress = { pct ->
                        _uiState.update { it.copy(progress = pct) }
                    },
                )
                _uiState.update {
                    it.copy(
                        isBusy = false,
                        busyLabel = null,
                        progress = null,
                        banner = BridgeBanner.Success(
                            appContext.getString(R.string.status_uploaded_ok, media.displayName),
                        ),
                    )
                }
            } catch (e: Exception) {
                _uiState.update { it.copy(isBusy = false, busyLabel = null, progress = null) }
                showError(appContext.getString(R.string.error_transfer_failed, e.message ?: "upload error"))
            } finally {
                stagingFile?.delete()
            }
        }
    }

    private fun startHostSendSession(uriString: String) {
        viewModelScope.launch {
            stopHostServer()
            _uiState.update {
                it.copy(
                    selectedTab = BridgeTab.TRANSFER,
                    transferSubTab = TransferSubTab.HOST,
                    isBusy = true,
                    busyLabel = null,
                    banner = null,
                )
            }
            try {
                val endpoints = withContext(Dispatchers.IO) { NetworkUtils.discoverLanEndpoints() }
                if (endpoints.isEmpty()) {
                    _uiState.update { it.copy(isBusy = false) }
                    showError(appContext.getString(R.string.error_no_network))
                    return@launch
                }

                val media = mediaRepository.inspectMedia(uriString)
                if (!media.isVerifiedMotionPhoto) {
                    _uiState.update { it.copy(isBusy = false) }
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
                _uiState.update {
                    it.copy(
                        selectedTab = BridgeTab.TRANSFER,
                        transferSubTab = TransferSubTab.HOST,
                        isBusy = false,
                        hostSession = session,
                        hostQrBitmap = qrBitmap,
                    )
                }
            } catch (e: Exception) {
                stopHostServer()
                _uiState.update { it.copy(isBusy = false) }
                showError(appContext.getString(R.string.error_server_failed, e.message ?: "unknown"))
            }
        }
    }

    private fun startHostReceiveSession() {
        viewModelScope.launch {
            stopHostServer()
            _uiState.update {
                it.copy(
                    selectedTab = BridgeTab.TRANSFER,
                    transferSubTab = TransferSubTab.HOST,
                    isBusy = true,
                    busyLabel = null,
                    banner = null,
                )
            }
            try {
                val endpoints = withContext(Dispatchers.IO) { NetworkUtils.discoverLanEndpoints() }
                if (endpoints.isEmpty()) {
                    _uiState.update { it.copy(isBusy = false) }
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
                            _uiState.update { state ->
                                val session = state.hostSession ?: return@update state
                                state.copy(
                                    lastSavedMedia = saved,
                                    recentItems = updatedHistory,
                                    hostSession = session.copy(
                                        transferCount = session.transferCount + 1,
                                        lastEventFilename = saved.displayName,
                                    ),
                                    banner = BridgeBanner.Success(
                                        appContext.getString(
                                            R.string.status_saved_gallery,
                                            "${saved.relativePath}/${saved.displayName}",
                                            TransferProtocol.formatByteSize(saved.sizeBytes),
                                        ),
                                    ),
                                )
                            }
                            true to "Saved ${saved.displayName}"
                        } catch (e: Exception) {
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
                        selectedTab = BridgeTab.TRANSFER,
                        transferSubTab = TransferSubTab.HOST,
                        isBusy = false,
                        hostSession = session,
                        hostQrBitmap = qrBitmap,
                    )
                }
            } catch (e: Exception) {
                stopHostServer()
                _uiState.update { it.copy(isBusy = false) }
                showError(appContext.getString(R.string.error_server_failed, e.message ?: "unknown"))
            }
        }
    }

    private suspend fun recordReceivedHistory(
        sourceFile: File,
        saved: com.livephotostudio.bridge.domain.SavedMedia,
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
            passVerdict = if (hasSeft) MotionPassVerdict.PASS else MotionPassVerdict.CAUTION,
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
        _uiState.update { it.copy(hostSession = null, hostQrBitmap = null) }
    }

    private fun showError(message: String) {
        _uiState.update { it.copy(banner = BridgeBanner.Error(message)) }
    }

    override fun onCleared() {
        super.onCleared()
        previewExtractJob?.cancel()
        activeServer?.stop()
        activeServer = null
        hostedTempFile?.delete()
        hostedTempFile = null
    }
}
