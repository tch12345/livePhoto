package com.livephotostudio.bridge.data

import android.content.ContentValues
import android.content.Context
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import com.livephotostudio.bridge.codec.photoDates
import com.livephotostudio.bridge.domain.MediaRepository
import com.livephotostudio.bridge.domain.PickedMedia
import com.livephotostudio.bridge.domain.SavedMedia
import com.livephotostudio.bridge.domain.TransferProtocol
import com.livephotostudio.core.MotionPhotoInfo
import com.livephotostudio.core.PhotoFileException
import com.livephotostudio.core.inspectMotionPhoto
import com.livephotostudio.core.setPhotoDates
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.util.Locale

/**
 * Android Scoped Storage (API 29+) and legacy DCIM (API 26-28) MediaStore repository.
 */
class MediaStoreRepository(
    private val context: Context,
) : MediaRepository {

    companion object {
        const val GALLERY_SUBFOLDER = "LivePhotoStudio"
        private const val COPY_BUFFER_BYTES = 64 * 1024
    }

    /** null for a photo that does not move. Reads only small pieces of the file, however long its video is. */
    private fun motionInfo(file: File): MotionPhotoInfo? = try {
        inspectMotionPhoto(file.path)
    } catch (_: PhotoFileException) {
        null
    }

    override suspend fun inspectMedia(uriString: String): PickedMedia =
        withContext(Dispatchers.IO) {
            val uri = Uri.parse(uriString)
            if (uri.scheme.equals("file", ignoreCase = true) && !uri.path.isNullOrBlank()) {
                val localFile = File(uri.path!!)
                val displayName = TransferProtocol.sanitizeFilename(localFile.name, "media.jpg")
                val sizeBytes = if (localFile.isFile) localFile.length() else 0L
                val mimeType = guessMimeType(displayName)
                val isVideo = mimeType.startsWith("video/", ignoreCase = true)
                val isJpeg = mimeType.equals("image/jpeg", ignoreCase = true)
                val motionInfo = if (isJpeg && sizeBytes > 0L) {
                    motionInfo(localFile)
                } else {
                    null
                }
                return@withContext PickedMedia(
                    uriString = uriString,
                    displayName = displayName,
                    sizeBytes = sizeBytes,
                    mimeType = mimeType,
                    motionPhotoInfo = motionInfo,
                    isVideo = isVideo,
                )
            }

            val resolver = context.contentResolver
            var displayName = "media_${System.currentTimeMillis()}"
            var sizeBytes = -1L

            resolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                null,
                null,
                null,
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (nameIdx >= 0 && !cursor.isNull(nameIdx)) {
                        displayName = cursor.getString(nameIdx)
                    }
                    if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) {
                        sizeBytes = cursor.getLong(sizeIdx)
                    }
                }
            }

            val mimeType = resolver.getType(uri) ?: guessMimeType(displayName)
            val isVideo = mimeType.startsWith("video/", ignoreCase = true)
            val isJpeg = mimeType.equals("image/jpeg", ignoreCase = true) ||
                displayName.endsWith(".jpg", ignoreCase = true) ||
                displayName.endsWith(".jpeg", ignoreCase = true)

            var motionInfo: MotionPhotoInfo? = null
            if (isJpeg) {
                val copy = copyToTempFile(uriString, "inspect_")
                try {
                    sizeBytes = copy.length()
                    motionInfo = motionInfo(copy)
                } finally {
                    copy.delete()
                }
            } else if (sizeBytes < 0L) {
                sizeBytes = resolver.openAssetFileDescriptor(uri, "r")?.use { it.length } ?: 0L
            }

            PickedMedia(
                uriString = uriString,
                displayName = TransferProtocol.sanitizeFilename(displayName, "media.jpg"),
                sizeBytes = sizeBytes.coerceAtLeast(0L),
                mimeType = mimeType,
                motionPhotoInfo = motionInfo,
                isVideo = isVideo,
            )
        }

    override suspend fun copyToTempFile(uriString: String, prefix: String): File =
        withContext(Dispatchers.IO) {
            val uri = Uri.parse(uriString)
            val tempDir = File(context.cacheDir, "bridge-staging").apply { mkdirs() }
            val dest = File.createTempFile(prefix, ".tmp", tempDir)
            try {
                val input = if (uri.scheme.equals("file", ignoreCase = true) && !uri.path.isNullOrBlank()) {
                    FileInputStream(File(uri.path!!))
                } else {
                    context.contentResolver.openInputStream(uri)
                        ?: throw IOException("Unable to open selected file")
                }
                input.use { src ->
                    FileOutputStream(dest).use { out ->
                        val buffer = ByteArray(COPY_BUFFER_BYTES)
                        while (true) {
                            val read = src.read(buffer)
                            if (read <= 0) break
                            out.write(buffer, 0, read)
                        }
                        out.flush()
                    }
                }
                dest
            } catch (e: Exception) {
                dest.delete()
                throw e
            }
        }

    override suspend fun saveMotionPhotoToGallery(
        sourceFile: File,
        suggestedFilename: String,
    ): SavedMedia = withContext(Dispatchers.IO) {
        if (!sourceFile.isFile || sourceFile.length() <= 0L) {
            throw IOException("Downloaded file is empty")
        }
        // The app's own temporary copy, never a file of the user.
        setPhotoDates(sourceFile.path, photoDates())

        val motionInfo = motionInfo(sourceFile)

        val finalFilename = TransferProtocol.ensureMotionPhotoFilename(
            rawName = suggestedFilename,
            isMotionPhoto = motionInfo != null,
            timestampSec = System.currentTimeMillis() / 1000L,
        )
        val relativePath = "${Environment.DIRECTORY_DCIM}/$GALLERY_SUBFOLDER"

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            saveViaScopedStorage(sourceFile, finalFilename, relativePath, motionInfo)
        } else {
            saveViaLegacyDcim(sourceFile, finalFilename, relativePath, motionInfo)
        }
    }

    override suspend fun saveNewFile(sourceFile: File, filename: String, mimeType: String, folder: String?): SavedMedia =
        withContext(Dispatchers.IO) {
            if (sourceFile.length() <= 0L) throw IOException("The new file is empty")
            val subfolder = listOfNotNull(GALLERY_SUBFOLDER, folder).joinToString("/")
            val relativePath = "${Environment.DIRECTORY_DCIM}/$subfolder"
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                saveViaScopedStorage(sourceFile, filename, relativePath, null, mimeType)
            } else {
                saveViaLegacyDcim(sourceFile, filename, relativePath, null, mimeType, subfolder)
            }
        }

    override suspend fun deleteSaved(uriString: String) {
        withContext(Dispatchers.IO) {
            val uri = Uri.parse(uriString)
            if (uri.scheme == "file") {
                File(uri.path!!).delete()
                MediaScannerConnection.scanFile(context, arrayOf(uri.path), null, null)
            } else {
                context.contentResolver.delete(uri, null, null)
            }
        }
    }

    private fun saveViaScopedStorage(
        sourceFile: File,
        filename: String,
        relativePath: String,
        motionInfo: MotionPhotoInfo?,
        mimeType: String = "image/jpeg",
    ): SavedMedia {
        val collection = if (mimeType.startsWith("video/")) {
            MediaStore.Video.Media.EXTERNAL_CONTENT_URI
        } else {
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        }
        val resolver = context.contentResolver
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, filename)
            put(MediaStore.Images.Media.MIME_TYPE, mimeType)
            put(MediaStore.Images.Media.RELATIVE_PATH, relativePath)
            put(MediaStore.Images.Media.IS_PENDING, 1)
        }
        val itemUri = resolver.insert(collection, values)
            ?: throw IOException("MediaStore failed to allocate gallery entry")

        try {
            val out = resolver.openOutputStream(itemUri)
                ?: throw IOException("MediaStore failed to open output stream")
            out.use { dst ->
                FileInputStream(sourceFile).use { src ->
                    val buffer = ByteArray(COPY_BUFFER_BYTES)
                    while (true) {
                        val read = src.read(buffer)
                        if (read <= 0) break
                        dst.write(buffer, 0, read)
                    }
                    dst.flush()
                }
            }
            val publishValues = ContentValues().apply {
                put(MediaStore.Images.Media.IS_PENDING, 0)
            }
            resolver.update(itemUri, publishValues, null, null)
            return SavedMedia(
                uriString = itemUri.toString(),
                displayName = filename,
                relativePath = relativePath,
                sizeBytes = sourceFile.length(),
                motionPhotoInfo = motionInfo,
            )
        } catch (e: Exception) {
            resolver.delete(itemUri, null, null)
            throw e
        }
    }

    @Suppress("DEPRECATION")
    private fun saveViaLegacyDcim(
        sourceFile: File,
        filename: String,
        relativePath: String,
        motionInfo: MotionPhotoInfo?,
        mimeType: String = "image/jpeg",
        subfolder: String = GALLERY_SUBFOLDER,
    ): SavedMedia {
        val dcimDir = File(
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DCIM),
            subfolder,
        )
        val targetDir = if (dcimDir.exists() || dcimDir.mkdirs()) {
            dcimDir
        } else {
            File(context.getExternalFilesDir(Environment.DIRECTORY_PICTURES), subfolder)
                .apply { mkdirs() }
        }

        val destFile = nextCollisionSafeFile(targetDir, filename)
        FileInputStream(sourceFile).use { src ->
            FileOutputStream(destFile).use { dst ->
                val buffer = ByteArray(COPY_BUFFER_BYTES)
                while (true) {
                    val read = src.read(buffer)
                    if (read <= 0) break
                    dst.write(buffer, 0, read)
                }
                dst.flush()
            }
        }
        MediaScannerConnection.scanFile(
            context,
            arrayOf(destFile.absolutePath),
            arrayOf(mimeType),
            null,
        )
        return SavedMedia(
            uriString = Uri.fromFile(destFile).toString(),
            displayName = destFile.name,
            relativePath = relativePath,
            sizeBytes = destFile.length(),
            motionPhotoInfo = motionInfo,
        )
    }

    private fun nextCollisionSafeFile(dir: File, filename: String): File {
        var candidate = File(dir, filename)
        if (!candidate.exists()) return candidate
        val stem = filename.substringBeforeLast('.')
        val ext = filename.substringAfterLast('.', "jpg")
        var counter = 1
        while (candidate.exists()) {
            candidate = File(dir, "${stem}_$counter.$ext")
            counter++
        }
        return candidate
    }

    private fun guessMimeType(filename: String): String {
        val lower = filename.lowercase(Locale.US)
        return when {
            lower.endsWith(".jpg") || lower.endsWith(".jpeg") -> "image/jpeg"
            lower.endsWith(".mp4") -> "video/mp4"
            lower.endsWith(".mov") -> "video/quicktime"
            lower.endsWith(".heic") || lower.endsWith(".heif") -> "image/heic"
            else -> "application/octet-stream"
        }
    }
}
