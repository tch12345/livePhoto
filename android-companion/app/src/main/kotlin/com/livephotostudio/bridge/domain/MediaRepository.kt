package com.livephotostudio.bridge.domain

import java.io.File

/**
 * Repository contract abstracting Android ContentResolver & MediaStore access from domain/UI layers.
 */
interface MediaRepository {
    suspend fun inspectMedia(uriString: String): PickedMedia

    suspend fun copyToTempFile(uriString: String, prefix: String): File

    suspend fun saveMotionPhotoToGallery(sourceFile: File, suggestedFilename: String): SavedMedia

    /** Saves a copy of [sourceFile] next to the app's photos, as a new file. [folder] is a folder of its own there. */
    suspend fun saveNewFile(sourceFile: File, filename: String, mimeType: String, folder: String? = null): SavedMedia

    /** Deletes a file that this app has just saved. */
    suspend fun deleteSaved(uriString: String)
}
