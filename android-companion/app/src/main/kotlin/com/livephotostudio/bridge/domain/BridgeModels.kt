package com.livephotostudio.bridge.domain

import com.livephotostudio.bridge.codec.MotionPhotoInfo

/**
 * Pure Kotlin domain models for LivePhoto Studio Android (zero Android framework dependencies).
 */
enum class BridgeTab {
    STUDIO,
    TRANSFER,
    RECENT,
}

enum class TransferSubTab {
    SCAN,
    HOST,
}

enum class ScanPurpose {
    RECEIVE_MOTION_PHOTO,
    SEND_MEDIA,
}

enum class HostMode {
    SEND_MOTION_PHOTO,
    RECEIVE_MOTION_PHOTO,
}

data class LanEndpoint(
    val ip: String,
    val interfaceName: String,
    val isHotspot: Boolean,
)

data class PickedMedia(
    val uriString: String,
    val displayName: String,
    val sizeBytes: Long,
    val mimeType: String,
    val motionPhotoInfo: MotionPhotoInfo?,
    val isVideo: Boolean,
    val fromShareSheet: Boolean = false,
) {
    val isVerifiedMotionPhoto: Boolean get() = motionPhotoInfo != null
}

data class SavedMedia(
    val uriString: String,
    val displayName: String,
    val relativePath: String,
    val sizeBytes: Long,
    val motionPhotoInfo: MotionPhotoInfo?,
)

data class HostSessionInfo(
    val mode: HostMode,
    val port: Int,
    val token: String,
    val endpoints: List<LanEndpoint>,
    val selectedEndpointIndex: Int = 0,
    val sharedFilename: String? = null,
    val transferCount: Int = 0,
    val lastEventFilename: String? = null,
) {
    val activeEndpoint: LanEndpoint
        get() = endpoints[selectedEndpointIndex.coerceIn(0, (endpoints.size - 1).coerceAtLeast(0))]

    val shareUrl: String
        get() = "http://${activeEndpoint.ip}:$port/$token/"
}
