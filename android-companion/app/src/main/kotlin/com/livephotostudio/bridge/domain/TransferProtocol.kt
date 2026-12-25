package com.livephotostudio.bridge.domain

import java.io.ByteArrayOutputStream
import java.net.URI
import java.nio.charset.StandardCharsets
import java.util.Locale

/**
 * Pure Kotlin protocol utilities shared between the LAN HTTP client and local HTTP server.
 * Compatible with PC `LivePhoto Studio` (`src-tauri/src/transfer.rs`) and iPhone `LivePhoto Receiver`.
 */
object TransferProtocol {
    private val KNOWN_SUFFIXES = listOf(
        "/android.jpg",
        "/manifest.json",
        "/upload",
        "/done",
        "/photo",
        "/video",
        "/livephoto.zip",
    )

    /**
     * Normalizes a scanned QR URL or `livephotostudio://import?manifest=...` deep link into a
     * canonical transfer base URL without a trailing slash (e.g. `http://192.168.1.10:54321/abc`).
     * Returns null if the input is not a valid HTTP(S) LAN transfer URL.
     */
    fun normalizeBaseUrl(rawInput: String): String? {
        val trimmed = rawInput.trim()
        if (trimmed.isEmpty()) return null

        val candidate = if (trimmed.startsWith("livephotostudio://", ignoreCase = true)) {
            extractQueryParam(trimmed, "manifest")?.let(::percentDecode) ?: return null
        } else {
            trimmed
        }

        val uri = try {
            URI(candidate)
        } catch (_: Exception) {
            return null
        }

        val scheme = uri.scheme?.lowercase(Locale.US) ?: return null
        if (scheme != "http" && scheme != "https") return null
        val host = uri.host?.takeIf { it.isNotBlank() } ?: return null
        val portPart = if (uri.port > 0) ":${uri.port}" else ""

        var path = (uri.rawPath ?: "").trimEnd('/')
        for (suffix in KNOWN_SUFFIXES) {
            if (path.endsWith(suffix, ignoreCase = true)) {
                path = path.substring(0, path.length - suffix.length).trimEnd('/')
                break
            }
        }

        return "$scheme://$host$portPart$path"
    }

    fun androidDownloadUrl(baseUrl: String): String = "${baseUrl.trimEnd('/')}/android.jpg"

    fun uploadUrl(baseUrl: String): String = "${baseUrl.trimEnd('/')}/upload"

    fun doneUrl(baseUrl: String): String = "${baseUrl.trimEnd('/')}/done"

    fun manifestUrl(baseUrl: String): String = "${baseUrl.trimEnd('/')}/manifest.json"

    /**
     * Builds the Android direct-host `manifest.json` payload matching the LivePhoto Studio schema.
     */
    fun buildAndroidManifestJson(
        baseUrl: String,
        filename: String,
        title: String,
    ): String {
        val cleanBase = baseUrl.trimEnd('/')
        val dlUrl = "$cleanBase/android.jpg"
        return buildString {
            append('{')
            append("\"version\":1,")
            append("\"kind\":\"android_motion_photo\",")
            append("\"title\":\"${escapeJson(title)}\",")
            append("\"filename\":\"${escapeJson(filename)}\",")
            append("\"download_url\":\"${escapeJson(dlUrl)}\",")
            append("\"photo_url\":\"${escapeJson(dlUrl)}\"")
            append('}')
        }
    }

    /**
     * RFC 3986 percent-encoder for `X-Filename` headers and query parameters.
     */
    fun percentEncode(input: String): String {
        val bytes = input.toByteArray(StandardCharsets.UTF_8)
        val out = StringBuilder(bytes.size)
        for (b in bytes) {
            val v = b.toInt() and 0xFF
            val isUnreserved = (v in 'a'.code..'z'.code) ||
                (v in 'A'.code..'Z'.code) ||
                (v in '0'.code..'9'.code) ||
                v == '-'.code || v == '_'.code || v == '.'.code || v == '~'.code
            if (isUnreserved) {
                out.append(v.toChar())
            } else {
                out.append('%')
                out.append(HEX_CHARS[(v ushr 4) and 0x0F])
                out.append(HEX_CHARS[v and 0x0F])
            }
        }
        return out.toString()
    }

    /**
     * Percent-decodes UTF-8 strings (e.g. incoming `X-Filename` header).
     */
    fun percentDecode(input: String): String {
        val bytes = input.toByteArray(StandardCharsets.UTF_8)
        val out = ByteArrayOutputStream(bytes.size)
        var i = 0
        while (i < bytes.size) {
            if (bytes[i] == '%'.code.toByte() && i + 2 < bytes.size) {
                val hi = hexDigit(bytes[i + 1])
                val lo = hexDigit(bytes[i + 2])
                if (hi >= 0 && lo >= 0) {
                    out.write((hi shl 4) or lo)
                    i += 3
                    continue
                }
            }
            out.write(bytes[i].toInt() and 0xFF)
            i++
        }
        return String(out.toByteArray(), StandardCharsets.UTF_8)
    }

    /**
     * Sanitizes a remote filename to prevent path traversal or invalid filesystem characters.
     */
    fun sanitizeFilename(raw: String?, fallback: String): String {
        if (raw.isNullOrBlank()) return fallback
        val decoded = percentDecode(raw)
        val leaf = decoded.substringAfterLast('/').substringAfterLast('\\').trim()
        val cleaned = buildString(leaf.length) {
            for (ch in leaf) {
                val safe = ch.isLetterOrDigit() || ch == '.' || ch == '-' || ch == '_' || ch == ' '
                append(if (safe) ch else '_')
            }
        }.trim().trimStart('.')
        return cleaned.takeIf { it.isNotEmpty() }?.take(120) ?: fallback
    }

    /**
     * Ensures Motion Photo files saved to Android Gallery follow the `MVIMG_*.jpg` convention
     * recognized by Pixel, Samsung, Xiaomi, OPPO, vivo, and Google Photos.
     */
    fun ensureMotionPhotoFilename(rawName: String, isMotionPhoto: Boolean, timestampSec: Long): String {
        val safe = sanitizeFilename(rawName, "MVIMG_$timestampSec.jpg")
        val withExt = if (
            safe.endsWith(".jpg", ignoreCase = true) ||
            safe.endsWith(".jpeg", ignoreCase = true)
        ) {
            safe
        } else {
            val stem = safe.substringBeforeLast('.').ifBlank { "LivePhoto_$timestampSec" }
            "$stem.jpg"
        }
        return if (isMotionPhoto && !withExt.startsWith("MVIMG_", ignoreCase = true)) {
            "MVIMG_$withExt"
        } else {
            withExt
        }
    }

    /**
     * Builds an ASCII-safe HTTP `Content-Disposition` header with RFC 5987 UTF-8 filename*.
     */
    fun contentDispositionAttachment(filename: String): String {
        val asciiSafe = buildString(filename.length) {
            for (ch in filename) {
                val ok = (ch in 'a'..'z') || (ch in 'A'..'Z') || (ch in '0'..'9') ||
                    ch == '.' || ch == '-' || ch == '_'
                append(if (ok) ch else '_')
            }
        }.ifBlank { "MVIMG_LivePhoto.jpg" }
        val utf8Encoded = percentEncode(filename)
        return "attachment; filename=\"$asciiSafe\"; filename*=UTF-8''$utf8Encoded"
    }

    /**
     * Extracts filename from an HTTP `Content-Disposition` header if present.
     */
    fun parseContentDispositionFilename(header: String?): String? {
        if (header.isNullOrBlank()) return null
        val utf8Marker = "filename*="
        val utf8Idx = header.indexOf(utf8Marker, ignoreCase = true)
        if (utf8Idx >= 0) {
            val rest = header.substring(utf8Idx + utf8Marker.length).substringBefore(';').trim()
            val cleaned = rest.removePrefix("UTF-8''").removePrefix("utf-8''").trim('"', '\'')
            if (cleaned.isNotEmpty()) return percentDecode(cleaned)
        }
        val plainMarker = "filename="
        val plainIdx = header.indexOf(plainMarker, ignoreCase = true)
        if (plainIdx >= 0) {
            val rest = header.substring(plainIdx + plainMarker.length).substringBefore(';').trim()
            val cleaned = rest.trim('"', '\'')
            if (cleaned.isNotEmpty()) return cleaned
        }
        return null
    }

    fun formatByteSize(bytes: Long): String {
        val safe = bytes.coerceAtLeast(0L)
        return when {
            safe < 1024L -> "$safe B"
            safe < 1024L * 1024L -> String.format(Locale.US, "%.1f KB", safe / 1024.0)
            else -> String.format(Locale.US, "%.2f MB", safe / (1024.0 * 1024.0))
        }
    }

    fun escapeJson(input: String): String = buildString(input.length) {
        for (ch in input) {
            when (ch) {
                '\\' -> append("\\\\")
                '"' -> append("\\\"")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                '\t' -> append("\\t")
                else -> append(ch)
            }
        }
    }

    fun escapeHtml(input: String): String =
        input
            .replace("&", "&amp;")
            .replace("<", "&lt;")
            .replace(">", "&gt;")
            .replace("\"", "&quot;")

    private fun extractQueryParam(url: String, key: String): String? {
        val query = url.substringAfter('?', "")
        if (query.isEmpty()) return null
        for (pair in query.split('&')) {
            val k = pair.substringBefore('=')
            if (k.equals(key, ignoreCase = true)) {
                return pair.substringAfter('=', "").takeIf { it.isNotEmpty() }
            }
        }
        return null
    }

    private fun hexDigit(b: Byte): Int = when (val c = b.toInt() and 0xFF) {
        in '0'.code..'9'.code -> c - '0'.code
        in 'a'.code..'f'.code -> c - 'a'.code + 10
        in 'A'.code..'F'.code -> c - 'A'.code + 10
        else -> -1
    }

    private val HEX_CHARS = charArrayOf(
        '0', '1', '2', '3', '4', '5', '6', '7',
        '8', '9', 'A', 'B', 'C', 'D', 'E', 'F',
    )
}
