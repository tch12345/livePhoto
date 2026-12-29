package com.livephotostudio.bridge.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.codec.MotionPhotoCodec
import com.livephotostudio.bridge.data.MediaStoreRepository
import com.livephotostudio.bridge.data.RecentHistoryStore
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.ClipTrim
import com.livephotostudio.bridge.domain.HostMode
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.LockScreen
import com.livephotostudio.bridge.domain.MediaRepository
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.domain.PanelFraming
import com.livephotostudio.bridge.domain.PixelRect
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.RecentItemSource
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.domain.StudioPreviewMode
import com.livephotostudio.bridge.domain.StudioTool
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.domain.checkFinishedPhoto
import com.livephotostudio.bridge.domain.clampTrimWindow
import com.livephotostudio.bridge.domain.fitZoom
import com.livephotostudio.bridge.domain.fixedTrimWindow
import com.livephotostudio.bridge.domain.isSmallVideo
import com.livephotostudio.bridge.domain.limitFraming
import com.livephotostudio.bridge.domain.needsEncoding
import com.livephotostudio.bridge.domain.recommendedTrimWindow
import com.livephotostudio.bridge.domain.writtenVideo
import com.livephotostudio.bridge.media.MotionMeter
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
import kotlin.math.roundToLong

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
    private var checkJob: Job? = null
    private var isScrubbing = false
    private var isReadingLive = false
    private var wantedLiveMs: Long? = null
    private var playbackJob: Job? = null
    private var playbackId = 0
    private var playbackClips: Map<String, PreviewClip> = emptyMap()

    init {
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
                    val parts = MotionPhotoCodec.extract(file.readBytes())
                    video.writeBytes(parts.videoBytes)
                    val uri = Uri.fromFile(video)
                    val info = VideoMotionPhotoCreator.probeVideo(appContext, uri)
                    val motion = try {
                        MotionMeter.measure(appContext, uri, 0L, info.durationMs * 1000L) { ensureActive() }.motion
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        null // judged by the other checks
                    }
                    checkFinishedPhoto(info, parts.presentationTimestampUs, motion)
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
            is BridgeUiEvent.StudioRangeChanged -> updateRange(event.span, event.part)
            is BridgeUiEvent.StudioScrubbing -> setScrubbing(event.isHeld)
            is BridgeUiEvent.StudioKeyframeChanged -> updateMainFrame(event.keyframeMs)
            is BridgeUiEvent.StudioDurationAndKeyframeChanged -> updateMainFrame(event.keyframeMs, event.clipDurationMs)
            is BridgeUiEvent.StudioPreviewModeSelected -> {
                stopPreview()
                _uiState.update { it.copy(studioPreviewMode = event.mode) }
            }
            is BridgeUiEvent.StudioToolSelected -> _uiState.update { it.copy(studioTool = event.tool) }
            is BridgeUiEvent.StudioKeepOriginalChanged -> {
                stopPreview()
                _uiState.update { it.copy(studioKeepOriginal = event.keep, studioCreatedResult = null) }
                refreshStills(debounceMs = 0L)
            }
            BridgeUiEvent.StudioFixClicked -> fixForIphone()
            BridgeUiEvent.StudioCreateMotionPhoto -> createStudioMotionPhoto()
            BridgeUiEvent.StudioClearVideo -> clearStudioVideo()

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
        viewModelScope.launch {
            stopPreview()
            _uiState.update {
                it.copy(
                    selectedTab = BridgeTab.STUDIO,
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
                        studioEdit = ClipEdit(
                            strength = if (isSmallVideo(info, ClipEdit())) LockScreen.SMALL_VIDEO_STRENGTH else 0.0,
                        ),
                        studioPanel = 0,
                        studioCollageStills = emptyMap(),
                        studioKeepOriginal = false,
                        studioMotion = null,
                        isLoadingPreview = true,
                        isProbing = false,
                    )
                }
                refreshStills(debounceMs = 0L)
                measureMotion()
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

    /** The main frame stays where it is as long as the clip still contains it, and moves with the whole clip. */
    private fun updateRange(span: ClipTrim.Span, part: ClipTrim.Part) {
        val video = _uiState.value.studioVideo ?: return
        val current = _uiState.value.studioPlan ?: return
        val startMs = (span.start * 1000).roundToLong()
        val lengthMs = (span.length * 1000).roundToLong()
        val main = if (part == ClipTrim.Part.WINDOW) current.keyframeMs + startMs - current.startMs else current.keyframeMs
        val plan = clampTrimWindow(video.durationMs, startMs, lengthMs, main)
        val lastFrameMs = (1500 / (if (video.fps > 0) video.fps else 30.0)).roundToLong()
        changePlan(
            plan,
            // A finger on a handle wants to see where the clip starts or ends.
            shownMs = when (part) {
                ClipTrim.Part.START -> plan.startMs
                ClipTrim.Part.END -> maxOf(plan.startMs, plan.endMs - lastFrameMs)
                ClipTrim.Part.WINDOW -> plan.keyframeMs
            },
        )
    }

    private fun updateMainFrame(keyframeMs: Long, clipDurationMs: Long? = null) {
        val video = _uiState.value.studioVideo ?: return
        val current = _uiState.value.studioPlan ?: return
        val plan = clampTrimWindow(video.durationMs, current.startMs, clipDurationMs ?: current.clipDurationMs, keyframeMs)
        // A longer clip can move its start; the main frame keeps its place in the clip.
        val moved = if (plan.startMs == current.startMs) {
            plan
        } else {
            clampTrimWindow(video.durationMs, plan.startMs, plan.clipDurationMs, keyframeMs + plan.startMs - current.startMs)
        }
        changePlan(moved, shownMs = moved.keyframeMs)
    }

    /** [shownMs] is the frame to show while a finger is down. */
    private fun changePlan(plan: StudioTrimPlan, shownMs: Long) {
        val old = _uiState.value.studioPlan
        if (plan == old || _uiState.value.isCreating) return
        stopPreview()
        _uiState.update { it.copy(studioPlan = plan, studioCreatedResult = null) }
        if (plan.startMs != old?.startMs || plan.endMs != old.endMs) measureMotion()
        if (isScrubbing) showLive(shownMs) else refreshStills(debounceMs = 85L)
    }

    /** Reads the chosen clip once the finger rests. The last result stays until then, so nothing flickers. */
    private fun measureMotion() {
        motionJob?.cancel()
        val video = _uiState.value.studioVideo ?: return
        val plan = _uiState.value.studioPlan ?: return
        motionJob = viewModelScope.launch {
            delay(350L)
            val motion = withContext(Dispatchers.IO) {
                try {
                    MotionMeter.measure(appContext, Uri.parse(video.uriString), plan.startMs * 1000L, plan.endMs * 1000L) {
                        ensureActive()
                    }.motion
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    null // such a clip is converted as it is
                }
            }
            _uiState.update { it.copy(studioMotion = motion) }
        }
    }

    private fun setScrubbing(isHeld: Boolean) {
        if (isHeld == isScrubbing) return
        isScrubbing = isHeld
        if (!isHeld) {
            wantedLiveMs = null
            refreshStills(debounceMs = 85L)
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
        // Size and frame rate can only change when the video is encoded.
        if (state.studioKeepOriginal && needsEncoding(video, ClipEdit(), keepOriginal = false, hasRepeats = false, startMs = 0L)) {
            onEvent(BridgeUiEvent.StudioKeepOriginalChanged(false))
        }
        val fixed = fixedTrimWindow(writtenVideo(video, _uiState.value.activeEdit, _uiState.value.studioKeepOriginal), plan)
        changePlan(fixed, shownMs = fixed.keyframeMs)
    }

    private fun clearStudioVideo() {
        previewExtractJob?.cancel()
        motionJob?.cancel()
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
                studioError = null,
                studioTool = StudioTool.TIMELINE,
                studioMotion = null,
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
            val main = readStill(video.uriString, plan.keyframeMs * 1000L, exact = state.willEncode)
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
        if (before.isCreating || before.studioKeepOriginal) return
        val changed = limited(change(before.studioEdit), video)
        if (changed == before.studioEdit) return
        stopPreview()
        _uiState.update {
            it.copy(
                studioEdit = changed,
                studioPanel = it.studioPanel.coerceAtMost(changed.collageVideos.size),
                studioCreatedResult = null,
                studioPreviewMode = StudioPreviewMode.LOCK_SCREEN,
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
            edit.copy(framing = moved)
        }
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
        val added = if (inCollage) state.activeEdit.collageVideos else emptyList()
        if (state.isCreating) return
        playbackJob = viewModelScope.launch {
            _uiState.update { it.copy(isLoadingPlayback = true) }
            try {
                val longSide = if (inCollage) 400 else 560
                val coverUs = plan.keyframeOffsetMs * 1000L + 1000L
                val clips = (listOf(video) + added).mapIndexed { index, one ->
                    val startUs = if (index == 0) plan.startMs * 1000L else 0L
                    val endUs = if (index == 0) startUs + coverUs else minOf(coverUs, one.durationMs * 1000L)
                    val backdrops = isLockScreen && !inCollage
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
                showStudioError(appContext.getString(R.string.studio_error_preview))
            }
        }
    }

    private fun createStudioMotionPhoto() {
        val state = _uiState.value
        val video = state.studioVideo ?: return
        val plan = state.studioPlan ?: return
        if (state.isCreating || plan.clipDurationMs <= 0L) return
        stopPreview()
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
            try {
                val result = VideoMotionPhotoCreator.createMotionPhoto(
                    context = appContext,
                    uri = Uri.parse(video.uriString),
                    videoInfo = video,
                    plan = plan,
                    mediaRepository = mediaRepository,
                    historyStore = historyStore,
                    edit = edit,
                    keepOriginal = state.studioKeepOriginal,
                    onStart = { isEncoded ->
                        _uiState.update { it.copy(creationStatus = appContext.getString(creationText(isEncoded))) }
                    },
                    onStepProgress = { share ->
                        _uiState.update {
                            it.copy(
                                creationProgress = share,
                                creationStatus = if (share >= 0.9f) appContext.getString(R.string.create_saving) else it.creationStatus,
                            )
                        }
                    },
                )
                val updatedHistory = historyStore.loadAll()
                _uiState.update {
                    it.copy(isCreating = false, studioCreatedResult = result, recentItems = updatedHistory)
                }
            } catch (e: Exception) {
                _uiState.update { it.copy(isCreating = false) }
                showStudioError(appContext.getString(R.string.studio_error_create, e.message ?: e.javaClass.simpleName))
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
        _uiState.update { it.copy(activeScanPurpose = null, manualUrl = rawContent.trim()) }
        when (purpose) {
            ScanPurpose.RECEIVE_MOTION_PHOTO -> receiveFromUrl(rawContent)
            ScanPurpose.SEND_MEDIA -> sendToUrl(rawContent)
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
        activeServer?.stop()
        activeServer = null
        hostedTempFile?.delete()
        hostedTempFile = null
    }
}
