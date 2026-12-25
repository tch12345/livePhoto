package com.livephotostudio.bridge.ui

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.livephotostudio.bridge.R
import com.livephotostudio.bridge.data.MediaStoreRepository
import com.livephotostudio.bridge.domain.BridgeTab
import com.livephotostudio.bridge.domain.HostMode
import com.livephotostudio.bridge.domain.HostSessionInfo
import com.livephotostudio.bridge.domain.MediaRepository
import com.livephotostudio.bridge.domain.ScanPurpose
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.bridge.network.LocalHttpServer
import com.livephotostudio.bridge.network.NetworkUtils
import com.livephotostudio.bridge.network.TransferClient
import com.livephotostudio.bridge.qr.QrCodeBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Unidirectional Data Flow (UDF) ViewModel coordinating LAN transfers, on-device QR hosting,
 * and MediaStore gallery integration.
 */
class BridgeViewModel(application: Application) : AndroidViewModel(application) {

    private val appContext = application.applicationContext
    private val mediaRepository: MediaRepository = MediaStoreRepository(appContext)
    private val transferClient = TransferClient()

    private val _uiState = MutableStateFlow(BridgeUiState())
    val uiState: StateFlow<BridgeUiState> = _uiState.asStateFlow()

    private var activeServer: LocalHttpServer? = null
    private var hostedTempFile: File? = null

    fun onEvent(event: BridgeUiEvent) {
        when (event) {
            is BridgeUiEvent.SelectTab -> _uiState.update { it.copy(selectedTab = event.tab) }
            is BridgeUiEvent.OpenScanner -> openScanner(event.purpose)
            BridgeUiEvent.CloseScanner -> _uiState.update { it.copy(activeScanPurpose = null) }
            is BridgeUiEvent.QrScanned -> handleScannedQr(event.rawContent)
            is BridgeUiEvent.MediaPickedForSend -> inspectPickedMediaForSend(event.uriString, event.fromShareSheet)
            is BridgeUiEvent.MediaPickedForHost -> startHostSendSession(event.uriString)
            is BridgeUiEvent.ManualUrlChanged -> _uiState.update { it.copy(manualUrl = event.value) }
            BridgeUiEvent.ManualReceiveClicked -> receiveFromUrl(_uiState.value.manualUrl)
            BridgeUiEvent.ManualSendClicked -> sendToUrl(_uiState.value.manualUrl)
            BridgeUiEvent.StartHostReceive -> startHostReceiveSession()
            is BridgeUiEvent.SelectHostEndpoint -> selectHostEndpoint(event.index)
            BridgeUiEvent.StopHostSession -> stopHostServer()
            BridgeUiEvent.DismissBanner -> _uiState.update { it.copy(banner = null) }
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

    private fun inspectPickedMediaForSend(uriString: String, fromShareSheet: Boolean) {
        viewModelScope.launch {
            _uiState.update {
                it.copy(
                    selectedTab = BridgeTab.SCAN,
                    isBusy = true,
                    busyLabel = null,
                    progress = null,
                    banner = null,
                )
            }
            try {
                val media = mediaRepository.inspectMedia(uriString, fromShareSheet = fromShareSheet)
                _uiState.update {
                    it.copy(
                        selectedMedia = media,
                        isBusy = false,
                    )
                }
            } catch (e: Exception) {
                _uiState.update { it.copy(isBusy = false) }
                showError(appContext.getString(R.string.error_transfer_failed, e.message ?: "read error"))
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
            _uiState.update { it.copy(isBusy = true, busyLabel = null, banner = null) }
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
                        selectedTab = BridgeTab.HOST,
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
            _uiState.update { it.copy(isBusy = true, busyLabel = null, banner = null) }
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
                    onUploadReceived = { tempFile, filename ->
                        try {
                            val saved = runBlocking {
                                mediaRepository.saveMotionPhotoToGallery(tempFile, filename)
                            }
                            _uiState.update { state ->
                                val session = state.hostSession ?: return@update state
                                state.copy(
                                    lastSavedMedia = saved,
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
                        selectedTab = BridgeTab.HOST,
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
        activeServer?.stop()
        activeServer = null
        hostedTempFile?.delete()
        hostedTempFile = null
    }
}
