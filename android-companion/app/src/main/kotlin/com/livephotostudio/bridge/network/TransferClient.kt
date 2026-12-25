package com.livephotostudio.bridge.network

import com.livephotostudio.bridge.domain.TransferProtocol
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

data class DownloadedTransferFile(
    val tempFile: File,
    val suggestedFilename: String,
    val sizeBytes: Long,
)

/**
 * LAN HTTP client speaking the exact protocols of:
 * - PC `LivePhoto Studio` (`GET /{token}/android.jpg`, `POST /{token}/upload` + `POST /{token}/done`)
 * - iPhone `LivePhoto Receiver` (`GET /{token}/android.jpg`, `POST /{token}/upload`)
 * - Android `LivePhoto Bridge` direct host mode
 */
class TransferClient {

    companion object {
        private const val CONNECT_TIMEOUT_MS = 10_000
        private const val READ_TIMEOUT_MS = 60_000
        private const val BUFFER_BYTES = 64 * 1024
    }

    suspend fun downloadMotionPhoto(
        scannedUrl: String,
        cacheDir: File,
        onProgress: (Float) -> Unit = {},
    ): DownloadedTransferFile = withContext(Dispatchers.IO) {
        val baseUrl = TransferProtocol.normalizeBaseUrl(scannedUrl)
            ?: throw IOException("Invalid LAN transfer URL")
        val targetUrl = TransferProtocol.androidDownloadUrl(baseUrl)

        val conn = (URL(targetUrl).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = CONNECT_TIMEOUT_MS
            readTimeout = READ_TIMEOUT_MS
            instanceFollowRedirects = true
            setRequestProperty("Accept", "image/jpeg, */*")
        }

        try {
            val code = conn.responseCode
            if (code !in 200..299) {
                val errBody = conn.errorStream?.bufferedReader()?.use { it.readText() }?.take(200)
                throw IOException("HTTP $code${errBody?.takeIf { it.isNotBlank() }?.let { ": $it" } ?: ""}")
            }

            val totalBytes = conn.contentLengthLong
            val headerFilename = TransferProtocol.parseContentDispositionFilename(
                conn.getHeaderField("Content-Disposition"),
            )
            val suggestedName = TransferProtocol.sanitizeFilename(
                headerFilename,
                "MVIMG_${System.currentTimeMillis() / 1000L}.jpg",
            )

            val tempDir = File(cacheDir, "bridge-downloads").apply { mkdirs() }
            val tempFile = File.createTempFile("dl-", ".jpg", tempDir)

            try {
                var downloaded = 0L
                conn.inputStream.use { input ->
                    FileOutputStream(tempFile).use { output ->
                        val buffer = ByteArray(BUFFER_BYTES)
                        while (true) {
                            val read = input.read(buffer)
                            if (read <= 0) break
                            output.write(buffer, 0, read)
                            downloaded += read
                            if (totalBytes > 0L) {
                                onProgress((downloaded.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f))
                            }
                        }
                        output.flush()
                    }
                }
                if (downloaded <= 0L) {
                    throw IOException("Received empty response from sender")
                }
                onProgress(1f)
                DownloadedTransferFile(
                    tempFile = tempFile,
                    suggestedFilename = suggestedName,
                    sizeBytes = downloaded,
                )
            } catch (e: Exception) {
                tempFile.delete()
                throw e
            }
        } finally {
            conn.disconnect()
        }
    }

    suspend fun uploadFile(
        scannedUrl: String,
        file: File,
        filename: String,
        onProgress: (Float) -> Unit = {},
    ) = withContext(Dispatchers.IO) {
        val baseUrl = TransferProtocol.normalizeBaseUrl(scannedUrl)
            ?: throw IOException("Invalid LAN transfer URL")
        if (!file.isFile || file.length() <= 0L) {
            throw IOException("Selected file is empty or unreadable")
        }

        val totalBytes = file.length()
        val encodedName = TransferProtocol.percentEncode(filename)
        val uploadEndpoint = TransferProtocol.uploadUrl(baseUrl)

        val conn = (URL(uploadEndpoint).openConnection() as HttpURLConnection).apply {
            requestMethod = "POST"
            connectTimeout = CONNECT_TIMEOUT_MS
            readTimeout = READ_TIMEOUT_MS
            doOutput = true
            setFixedLengthStreamingMode(totalBytes)
            setRequestProperty("Content-Type", "application/octet-stream")
            setRequestProperty("X-Filename", encodedName)
        }

        try {
            var uploaded = 0L
            conn.outputStream.use { out ->
                FileInputStream(file).use { input ->
                    val buffer = ByteArray(BUFFER_BYTES)
                    while (true) {
                        val read = input.read(buffer)
                        if (read <= 0) break
                        out.write(buffer, 0, read)
                        uploaded += read
                        onProgress((uploaded.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f))
                    }
                    out.flush()
                }
            }

            val code = conn.responseCode
            if (code !in 200..299) {
                val errBody = conn.errorStream?.bufferedReader()?.use { it.readText() }?.take(240)
                throw IOException("Upload rejected (HTTP $code)${errBody?.takeIf { it.isNotBlank() }?.let { ": $it" } ?: ""}")
            }
            conn.inputStream?.use { it.readBytes() }
        } finally {
            conn.disconnect()
        }

        // Notify PC LivePhoto Studio that the batch is complete. iPhone LivePhoto Receiver imports
        // immediately on /upload and returns 404 for /done, which we intentionally ignore.
        notifyDoneBestEffort(TransferProtocol.doneUrl(baseUrl))
        onProgress(1f)
    }

    private fun notifyDoneBestEffort(doneEndpoint: String) {
        var conn: HttpURLConnection? = null
        try {
            conn = (URL(doneEndpoint).openConnection() as HttpURLConnection).apply {
                requestMethod = "POST"
                connectTimeout = 5_000
                readTimeout = 5_000
                doOutput = true
                setFixedLengthStreamingMode(0)
            }
            conn.outputStream.use { }
            conn.responseCode
        } catch (_: Exception) {
            // Optional endpoint for PC servers only.
        } finally {
            conn?.disconnect()
        }
    }
}
