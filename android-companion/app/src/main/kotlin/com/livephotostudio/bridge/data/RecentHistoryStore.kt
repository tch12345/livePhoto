package com.livephotostudio.bridge.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import com.livephotostudio.bridge.domain.MotionPassVerdict
import com.livephotostudio.bridge.domain.RecentHistoryItem
import com.livephotostudio.bridge.domain.RecentItemSource
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.nio.charset.StandardCharsets

/**
 * Atomic JSON history persistence (`filesDir/recent_history.json`) plus managed local copies
 * (`filesDir/recent_copies/`) so created & received Motion Photos can always be re-shared via QR
 * or Scan-Sent to iPhone/PC even after Scoped Storage URI grants expire.
 */
class RecentHistoryStore(
    private val context: Context,
) {
    companion object {
        private const val HISTORY_FILENAME = "recent_history.json"
        private const val COPIES_DIR_NAME = "recent_copies"
        private const val MAX_ITEMS = 50
        private const val COPY_BUFFER_BYTES = 64 * 1024
    }

    private val lock = Any()

    private fun historyFile(): File = File(context.filesDir, HISTORY_FILENAME)

    private fun copiesDir(): File = File(context.filesDir, COPIES_DIR_NAME).apply { mkdirs() }

    suspend fun loadAll(): List<RecentHistoryItem> = withContext(Dispatchers.IO) {
        synchronized(lock) {
            readAllLocked()
        }
    }

    suspend fun addItem(item: RecentHistoryItem): List<RecentHistoryItem> = withContext(Dispatchers.IO) {
        synchronized(lock) {
            val existing = readAllLocked().filterNot { it.id == item.id }
            val combined = listOf(item) + existing
            val kept = combined.take(MAX_ITEMS)
            val evicted = combined.drop(MAX_ITEMS)
            evicted.forEach { old ->
                old.localCopyPath?.let { path ->
                    runCatching { File(path).delete() }
                }
            }
            writeAllLocked(kept)
            kept
        }
    }

    suspend fun removeItem(id: String): List<RecentHistoryItem> = withContext(Dispatchers.IO) {
        synchronized(lock) {
            val current = readAllLocked()
            val target = current.firstOrNull { it.id == id }
            target?.localCopyPath?.let { path ->
                runCatching { File(path).delete() }
            }
            val updated = current.filterNot { it.id == id }
            writeAllLocked(updated)
            updated
        }
    }

    /** Empties the list and removes the app's own copies. The photos in the Gallery stay. */
    suspend fun clear(): List<RecentHistoryItem> = withContext(Dispatchers.IO) {
        synchronized(lock) {
            readAllLocked().forEach { item -> item.localCopyPath?.let { runCatching { File(it).delete() } } }
            writeAllLocked(emptyList())
            emptyList()
        }
    }

    suspend fun saveLocalCopy(id: String, filename: String, bytes: ByteArray): File =
        withContext(Dispatchers.IO) {
            val dir = copiesDir()
            val safeLeaf = filename.replace(Regex("[^A-Za-z0-9._-]"), "_").take(80)
            val dest = File(dir, "${id}_$safeLeaf")
            val tmp = File(dir, "${id}_$safeLeaf.tmp")
            FileOutputStream(tmp).use { out ->
                out.write(bytes)
                out.flush()
            }
            if (!tmp.renameTo(dest)) {
                tmp.copyTo(dest, overwrite = true)
                tmp.delete()
            }
            dest
        }

    suspend fun saveLocalCopyFromFile(id: String, filename: String, sourceFile: File): File =
        withContext(Dispatchers.IO) {
            val dir = copiesDir()
            val safeLeaf = filename.replace(Regex("[^A-Za-z0-9._-]"), "_").take(80)
            val dest = File(dir, "${id}_$safeLeaf")
            val tmp = File(dir, "${id}_$safeLeaf.tmp")
            FileInputStream(sourceFile).use { src ->
                FileOutputStream(tmp).use { dst ->
                    val buffer = ByteArray(COPY_BUFFER_BYTES)
                    while (true) {
                        val read = src.read(buffer)
                        if (read <= 0) break
                        dst.write(buffer, 0, read)
                    }
                    dst.flush()
                }
            }
            if (!tmp.renameTo(dest)) {
                tmp.copyTo(dest, overwrite = true)
                tmp.delete()
            }
            dest
        }

    /**
     * Loads a memory-safe downsampled thumbnail Bitmap for a recent item without blocking the UI.
     */
    suspend fun loadThumbnail(item: RecentHistoryItem, targetPx: Int = 240): Bitmap? =
        withContext(Dispatchers.IO) {
            val localFile = item.localCopyPath?.let { File(it) }?.takeIf { it.isFile }
            if (localFile != null) {
                return@withContext decodeSampledFile(localFile, targetPx)
            }
            runCatching {
                val uri = Uri.parse(item.contentUri)
                decodeSampledUri(uri, targetPx)
            }.getOrNull()
        }

    suspend fun loadThumbnail(file: File): Bitmap? = withContext(Dispatchers.IO) { decodeSampledFile(file, 240) }

    private fun decodeSampledFile(file: File, targetPx: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.absolutePath, bounds)
        val sampleSize = calculateInSampleSize(bounds.outWidth, bounds.outHeight, targetPx)
        val opts = BitmapFactory.Options().apply { inSampleSize = sampleSize }
        return BitmapFactory.decodeFile(file.absolutePath, opts)
    }

    private fun decodeSampledUri(uri: Uri, targetPx: Int): Bitmap? {
        val resolver = context.contentResolver
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        val sampleSize = calculateInSampleSize(bounds.outWidth, bounds.outHeight, targetPx)
        val opts = BitmapFactory.Options().apply { inSampleSize = sampleSize }
        return resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, opts) }
    }

    private fun calculateInSampleSize(width: Int, height: Int, targetPx: Int): Int {
        if (width <= 0 || height <= 0 || targetPx <= 0) return 1
        var sample = 1
        var halfW = width / 2
        var halfH = height / 2
        while (halfW >= targetPx && halfH >= targetPx) {
            sample *= 2
            halfW /= 2
            halfH /= 2
        }
        return sample.coerceAtLeast(1)
    }

    private fun readAllLocked(): List<RecentHistoryItem> {
        val file = historyFile()
        if (!file.isFile) return emptyList()
        return try {
            val raw = file.readText(StandardCharsets.UTF_8)
            if (raw.isBlank()) return emptyList()
            val array = JSONArray(raw)
            val result = ArrayList<RecentHistoryItem>(array.length())
            for (i in 0 until array.length()) {
                val obj = array.optJSONObject(i) ?: continue
                val sourceRaw = obj.optString("source", RecentItemSource.STUDIO_CREATED.name)
                val source = runCatching { RecentItemSource.valueOf(sourceRaw) }
                    .getOrDefault(RecentItemSource.STUDIO_CREATED)
                val verdictRaw = obj.optString("passVerdict", MotionPassVerdict.PASS.name)
                val passVerdict = runCatching { MotionPassVerdict.valueOf(verdictRaw) }
                    .getOrDefault(MotionPassVerdict.PASS)
                result.add(
                    RecentHistoryItem(
                        id = obj.optString("id"),
                        createdAtEpochMs = obj.optLong("createdAtEpochMs", 0L),
                        filename = obj.optString("filename", "MVIMG.jpg"),
                        contentUri = obj.optString("contentUri", ""),
                        localCopyPath = obj.optString("localCopyPath", "").takeIf { it.isNotBlank() },
                        width = obj.optInt("width", 0),
                        height = obj.optInt("height", 0),
                        durationMs = obj.optLong("durationMs", 0L),
                        fileSizeBytes = obj.optLong("fileSizeBytes", 0L),
                        source = source,
                        hasSamsungSeft = obj.optBoolean("hasSamsungSeft", true),
                        readinessScore = obj.optInt("readinessScore", 100),
                        passVerdict = passVerdict,
                    ),
                )
            }
            result.filter { it.id.isNotBlank() && it.contentUri.isNotBlank() }
        } catch (_: Exception) {
            // Preserve damaged history file rather than silently overwriting it.
            val backup = File(
                context.filesDir,
                "recent_history.damaged-${System.currentTimeMillis()}.json",
            )
            runCatching { file.renameTo(backup) }
            emptyList()
        }
    }

    private fun writeAllLocked(items: List<RecentHistoryItem>) {
        val array = JSONArray()
        for (item in items) {
            val obj = JSONObject().apply {
                put("id", item.id)
                put("createdAtEpochMs", item.createdAtEpochMs)
                put("filename", item.filename)
                put("contentUri", item.contentUri)
                put("localCopyPath", item.localCopyPath ?: "")
                put("width", item.width)
                put("height", item.height)
                put("durationMs", item.durationMs)
                put("fileSizeBytes", item.fileSizeBytes)
                put("source", item.source.name)
                put("hasSamsungSeft", item.hasSamsungSeft)
                put("readinessScore", item.readinessScore)
                put("passVerdict", item.passVerdict.name)
            }
            array.put(obj)
        }
        val target = historyFile()
        val tmp = File(context.filesDir, "$HISTORY_FILENAME.tmp")
        FileOutputStream(tmp).use { out ->
            out.write(array.toString(2).toByteArray(StandardCharsets.UTF_8))
            out.flush()
        }
        if (!tmp.renameTo(target)) {
            tmp.copyTo(target, overwrite = true)
            tmp.delete()
        }
    }
}
