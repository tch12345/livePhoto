package com.livephotostudio.bridge.network

import com.livephotostudio.bridge.domain.TransferProtocol
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.nio.charset.StandardCharsets
import java.util.Locale
import java.util.UUID
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * On-device LAN HTTP/1.1 server built on pure [ServerSocket].
 *
 * Compatible with PC `LivePhoto Studio`, iPhone `LivePhoto Receiver`, and another Android
 * `LivePhoto Bridge`:
 * - Send mode: `GET /{token}/`, `GET /{token}/photo`, `GET /{token}/android.jpg`, `GET /{token}/manifest.json`
 * - Receive mode: `GET /{token}/`, `POST /{token}/upload` (`X-Filename`), `POST /{token}/done`
 */
class LocalHttpServer(
    private val mode: Mode,
    private val cacheDir: File,
    private val onDownload: () -> Unit = {},
    private val timeLimitMs: Long = SESSION_LIMIT_MS,
    private val onExpired: () -> Unit = {},
    private val onUploadReceived: (tempFile: File, filename: String) -> Pair<Boolean, String> = { _, _ -> true to "OK" },
) {
    sealed class Mode {
        data class ServeMotionPhoto(
            val file: File,
            val filename: String,
            val title: String,
        ) : Mode()

        data object ReceiveMotionPhoto : Mode()
    }

    companion object {
        /** Sharing ends by itself, as on the Mac and Windows, so a forgotten session does not stay open. */
        const val SESSION_LIMIT_MS = 600_000L
        private const val MAX_HEADER_BYTES = 32 * 1024
        private const val MAX_UPLOAD_BYTES = 500L * 1024L * 1024L // 500 MB
        private const val STREAM_BUFFER_BYTES = 64 * 1024
        private const val SOCKET_TIMEOUT_MS = 30_000
        private const val ACCEPT_POLL_MS = 500
    }

    val token: String = UUID.randomUUID().toString().replace("-", "")

    private val running = AtomicBoolean(false)
    private var serverSocket: ServerSocket? = null
    private var acceptThread: Thread? = null
    private var workerPool: ExecutorService? = null

    val port: Int
        get() = serverSocket?.localPort ?: 0

    @Throws(IOException::class)
    fun start(): Int {
        if (!running.compareAndSet(false, true)) {
            return port
        }
        val socket = ServerSocket().apply {
            reuseAddress = true
            bind(InetSocketAddress("0.0.0.0", 0))
            // accept() must return now and then to notice the time limit.
            soTimeout = ACCEPT_POLL_MS
        }
        serverSocket = socket
        val pool = Executors.newCachedThreadPool()
        workerPool = pool

        val deadline = System.nanoTime() + timeLimitMs * 1_000_000L
        val thread = Thread({
            while (running.get() && !socket.isClosed) {
                if (System.nanoTime() >= deadline) {
                    expire(socket, pool)
                    break
                }
                try {
                    val client = socket.accept()
                    pool.execute { handleClient(client) }
                } catch (_: SocketTimeoutException) {
                    continue
                } catch (_: IOException) {
                    if (!running.get() || socket.isClosed) break
                }
            }
        }, "lp-http-accept").apply { isDaemon = true }
        acceptThread = thread
        thread.start()

        return socket.localPort
    }

    /** Takes no new phones, lets a running transfer finish, then reports the end. */
    private fun expire(socket: ServerSocket, pool: ExecutorService) {
        try {
            socket.close()
        } catch (_: IOException) {
        }
        pool.shutdown()
        try {
            while (!pool.awaitTermination(1, TimeUnit.SECONDS)) Unit
        } catch (_: InterruptedException) {
            return
        }
        if (running.get()) onExpired()
    }

    fun stop() {
        if (!running.compareAndSet(true, false)) return
        try {
            serverSocket?.close()
        } catch (_: Exception) {
        }
        serverSocket = null
        workerPool?.shutdownNow()
        workerPool = null
        acceptThread = null
    }

    private fun handleClient(socket: Socket) {
        socket.use { client ->
            try {
                client.soTimeout = SOCKET_TIMEOUT_MS
                val input = client.getInputStream()
                val output = client.getOutputStream()

                val parsed = readHttpHead(input) ?: run {
                    writeSimple(output, "400 Bad Request", "text/plain; charset=utf-8", "Bad Request".toByteArray())
                    return
                }

                val prefix = "/$token"
                val rawPath = parsed.path
                if (!rawPath.startsWith(prefix)) {
                    writeSimple(output, "404 Not Found", "text/plain; charset=utf-8", "Not Found".toByteArray())
                    return
                }
                val rest = rawPath.removePrefix(prefix)

                when (parsed.method) {
                    "GET", "HEAD" -> handleGetOrHead(parsed, rest, output, headOnly = parsed.method == "HEAD")
                    "POST" -> handlePost(parsed, rest, input, output)
                    else -> writeSimple(
                        output,
                        "405 Method Not Allowed",
                        "text/plain; charset=utf-8",
                        "Method Not Allowed".toByteArray(),
                    )
                }
            } catch (_: Exception) {
                // Connection closed or timed out by client.
            }
        }
    }

    private fun handleGetOrHead(
        req: ParsedHttpHead,
        rest: String,
        output: OutputStream,
        headOnly: Boolean,
    ) {
        if (rest.isEmpty()) {
            val redirect = "HTTP/1.1 302 Found\r\n" +
                "Location: /$token/\r\n" +
                "Content-Length: 0\r\n" +
                "Connection: close\r\n\r\n"
            output.write(redirect.toByteArray(StandardCharsets.US_ASCII))
            output.flush()
            return
        }

        when (mode) {
            is Mode.ServeMotionPhoto -> when (rest) {
                "/" -> {
                    val html = TransferHtmlPages.downloadPage(mode.title, mode.filename)
                    writeSimple(output, "200 OK", "text/html; charset=utf-8", html.toByteArray(StandardCharsets.UTF_8), headOnly = headOnly)
                }

                "/manifest.json" -> {
                    val hostHeader = req.headers["host"]?.takeIf { it.isNotBlank() } ?: "127.0.0.1:$port"
                    val baseUrl = "http://$hostHeader/$token"
                    val json = TransferProtocol.buildAndroidManifestJson(
                        baseUrl = baseUrl,
                        filename = mode.filename,
                        title = mode.title,
                    )
                    writeSimple(output, "200 OK", "application/json; charset=utf-8", json.toByteArray(StandardCharsets.UTF_8), headOnly = headOnly)
                }

                "/photo" -> {
                    streamFileResponse(
                        output = output,
                        file = mode.file,
                        contentType = "image/jpeg",
                        disposition = null,
                        headOnly = headOnly,
                    )
                }

                "/android.jpg" -> {
                    if (!headOnly) {
                        onDownload()
                    }
                    val safeName = TransferProtocol.sanitizeFilename(mode.filename, "MVIMG_LivePhoto.jpg")
                    streamFileResponse(
                        output = output,
                        file = mode.file,
                        contentType = "image/jpeg",
                        disposition = TransferProtocol.contentDispositionAttachment(safeName),
                        headOnly = headOnly,
                    )
                }

                else -> writeSimple(output, "404 Not Found", "text/plain; charset=utf-8", "Not Found".toByteArray(), headOnly = headOnly)
            }

            is Mode.ReceiveMotionPhoto -> when (rest) {
                "/" -> {
                    val html = TransferHtmlPages.uploadPage()
                    writeSimple(output, "200 OK", "text/html; charset=utf-8", html.toByteArray(StandardCharsets.UTF_8), headOnly = headOnly)
                }

                else -> writeSimple(output, "404 Not Found", "text/plain; charset=utf-8", "Not Found".toByteArray(), headOnly = headOnly)
            }
        }
    }

    private fun handlePost(
        req: ParsedHttpHead,
        rest: String,
        input: InputStream,
        output: OutputStream,
    ) {
        if (mode !is Mode.ReceiveMotionPhoto) {
            writeSimple(output, "404 Not Found", "text/plain; charset=utf-8", "Not Found".toByteArray())
            return
        }

        if (rest == "/done") {
            writeSimple(output, "200 OK", "application/json; charset=utf-8", "{\"ok\":true}".toByteArray())
            return
        }

        if (rest != "/upload") {
            writeSimple(output, "404 Not Found", "text/plain; charset=utf-8", "Not Found".toByteArray())
            return
        }

        val contentLength = req.headers["content-length"]?.toLongOrNull()
        if (contentLength == null) {
            writeSimple(output, "411 Length Required", "application/json; charset=utf-8", "{\"ok\":false,\"error\":\"content_length_required\"}".toByteArray())
            return
        }
        if (contentLength <= 0L) {
            writeSimple(output, "400 Bad Request", "application/json; charset=utf-8", "{\"ok\":false,\"error\":\"empty_upload\"}".toByteArray())
            return
        }
        if (contentLength > MAX_UPLOAD_BYTES) {
            writeSimple(output, "413 Payload Too Large", "application/json; charset=utf-8", "{\"ok\":false,\"error\":\"file_too_large\"}".toByteArray())
            return
        }

        if (req.headers["expect"]?.contains("100-continue", ignoreCase = true) == true) {
            output.write("HTTP/1.1 100 Continue\r\n\r\n".toByteArray(StandardCharsets.US_ASCII))
            output.flush()
        }

        val uploadDir = File(cacheDir, "bridge-uploads").apply { mkdirs() }
        val partFile = File(uploadDir, ".upload-${UUID.randomUUID()}.part")
        try {
            streamUploadToFile(input, req.initialBody, contentLength, partFile)
        } catch (_: IOException) {
            partFile.delete()
            writeSimple(output, "400 Bad Request", "application/json; charset=utf-8", "{\"ok\":false,\"error\":\"incomplete_upload\"}".toByteArray())
            return
        }

        val safeName = TransferProtocol.sanitizeFilename(req.headers["x-filename"], "MVIMG_Upload.jpg")
        val (ok, message) = try {
            onUploadReceived(partFile, safeName)
        } finally {
            partFile.delete()
        }

        val status = if (ok) "200 OK" else "422 Unprocessable Entity"
        val json = "{\"ok\":$ok,\"filename\":\"${TransferProtocol.escapeJson(safeName)}\",\"message\":\"${TransferProtocol.escapeJson(message)}\"}"
        writeSimple(output, status, "application/json; charset=utf-8", json.toByteArray(StandardCharsets.UTF_8))
    }

    @Throws(IOException::class)
    private fun streamUploadToFile(
        input: InputStream,
        initialBody: ByteArray,
        totalLength: Long,
        partFile: File,
    ) {
        var remaining = totalLength
        FileOutputStream(partFile).use { fos ->
            if (initialBody.isNotEmpty() && remaining > 0L) {
                val take = minOf(remaining, initialBody.size.toLong()).toInt()
                fos.write(initialBody, 0, take)
                remaining -= take
            }
            val buffer = ByteArray(STREAM_BUFFER_BYTES)
            while (remaining > 0L) {
                val toRead = minOf(remaining, buffer.size.toLong()).toInt()
                val n = input.read(buffer, 0, toRead)
                if (n <= 0) {
                    throw IOException("Client closed connection before upload completed")
                }
                fos.write(buffer, 0, n)
                remaining -= n
            }
            fos.flush()
        }
    }

    private fun streamFileResponse(
        output: OutputStream,
        file: File,
        contentType: String,
        disposition: String?,
        headOnly: Boolean,
    ) {
        if (!file.isFile) {
            writeSimple(output, "404 Not Found", "text/plain; charset=utf-8", "File unavailable".toByteArray(), headOnly = headOnly)
            return
        }
        val length = file.length()
        val header = buildString {
            append("HTTP/1.1 200 OK\r\n")
            append("Content-Type: $contentType\r\n")
            append("Content-Length: $length\r\n")
            append("Cache-Control: no-store\r\n")
            if (disposition != null) {
                append("Content-Disposition: $disposition\r\n")
            }
            append("Connection: close\r\n\r\n")
        }
        output.write(header.toByteArray(StandardCharsets.US_ASCII))
        if (!headOnly) {
            FileInputStream(file).use { fis ->
                val buffer = ByteArray(STREAM_BUFFER_BYTES)
                while (true) {
                    val read = fis.read(buffer)
                    if (read <= 0) break
                    output.write(buffer, 0, read)
                }
            }
        }
        output.flush()
    }

    private fun writeSimple(
        output: OutputStream,
        status: String,
        contentType: String,
        body: ByteArray,
        headOnly: Boolean = false,
    ) {
        val header = "HTTP/1.1 $status\r\n" +
            "Content-Type: $contentType\r\n" +
            "Content-Length: ${body.size}\r\n" +
            "Cache-Control: no-store\r\n" +
            "Connection: close\r\n\r\n"
        output.write(header.toByteArray(StandardCharsets.US_ASCII))
        if (!headOnly && body.isNotEmpty()) {
            output.write(body)
        }
        output.flush()
    }

    private data class ParsedHttpHead(
        val method: String,
        val path: String,
        val headers: Map<String, String>,
        val initialBody: ByteArray,
    )

    private fun readHttpHead(input: InputStream): ParsedHttpHead? {
        val raw = ByteArrayOutputStream(2048)
        val chunk = ByteArray(4096)
        var headerEnd = -1

        while (raw.size() <= MAX_HEADER_BYTES) {
            val read = input.read(chunk)
            if (read <= 0) break
            raw.write(chunk, 0, read)
            val current = raw.toByteArray()
            headerEnd = indexOfCrlf2(current)
            if (headerEnd >= 0) {
                val headText = String(current, 0, headerEnd, StandardCharsets.UTF_8)
                val bodyStart = headerEnd + 4
                val leftover = if (bodyStart < current.size) {
                    current.copyOfRange(bodyStart, current.size)
                } else {
                    ByteArray(0)
                }
                return parseHeadText(headText, leftover)
            }
        }
        return null
    }

    private fun parseHeadText(headText: String, initialBody: ByteArray): ParsedHttpHead? {
        val lines = headText.split("\r\n")
        val requestLine = lines.firstOrNull() ?: return null
        val parts = requestLine.split(' ').filter { it.isNotEmpty() }
        if (parts.size < 2) return null

        val method = parts[0].uppercase(Locale.US)
        val path = parts[1].substringBefore('?')
        val headers = HashMap<String, String>()
        for (i in 1 until lines.size) {
            val line = lines[i]
            val colon = line.indexOf(':')
            if (colon <= 0) continue
            val key = line.substring(0, colon).trim().lowercase(Locale.US)
            val value = line.substring(colon + 1).trim()
            headers[key] = value
        }
        return ParsedHttpHead(method = method, path = path, headers = headers, initialBody = initialBody)
    }

    private fun indexOfCrlf2(data: ByteArray): Int {
        for (i in 0..(data.size - 4)) {
            if (data[i] == 13.toByte() && data[i + 1] == 10.toByte() &&
                data[i + 2] == 13.toByte() && data[i + 3] == 10.toByte()
            ) {
                return i
            }
        }
        return -1
    }
}
