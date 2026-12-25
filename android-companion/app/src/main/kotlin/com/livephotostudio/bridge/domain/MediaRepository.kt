package com.livephotostudio.bridge.domain

import java.io.File

/**
 * Repository contract abstracting Android ContentResolver & MediaStore access from domain/UI layers.
 */
interface MediaRepository {
    suspend fun inspectMedia(uriString: String, fromShareSheet: Boolean = false): PickedMedia

    suspend fun copyToTempFile(uriString: String, prefix: String): File

    suspend fun saveMotionPhotoToGallery(sourceFile: File, suggestedFilename: String): SavedMedia
}
