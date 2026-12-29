package com.livephotostudio.bridge.codec

import java.io.ByteArrayOutputStream
import java.nio.charset.StandardCharsets
import kotlin.math.roundToLong

/**
 * Metadata summary verified from an Android Motion Photo `.jpg` file.
 */
data class MotionPhotoInfo(
    val jpegSize: Int,
    val videoSize: Int,
    val presentationTimestampUs: Long,
)

/**
 * Split components of an Android Motion Photo `.jpg`.
 */
data class ExtractedMotionPhoto(
    val jpegBytes: ByteArray,
    val videoBytes: ByteArray,
    val presentationTimestampUs: Long,
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is ExtractedMotionPhoto) return false
        return jpegBytes.contentEquals(other.jpegBytes) &&
            videoBytes.contentEquals(other.videoBytes) &&
            presentationTimestampUs == other.presentationTimestampUs
    }

    override fun hashCode(): Int {
        var result = jpegBytes.contentHashCode()
        result = 31 * result + videoBytes.contentHashCode()
        result = 31 * result + presentationTimestampUs.hashCode()
        return result
    }
}

sealed class MotionPhotoException(message: String) : Exception(message) {
    class NotAJpeg : MotionPhotoException("Cover image is not a valid JPEG")
    class EmptyVideo : MotionPhotoException("Paired video payload is empty")
    class MissingXmp : MotionPhotoException("Motion Photo XMP metadata is missing")
    class InvalidOffsets : MotionPhotoException("Motion Photo XMP video length does not match file")
    class InvalidVideoPayload : MotionPhotoException("Appended video does not start with an ISO ftyp box")
}

/**
 * Pure Kotlin Android Motion Photo (XMP v2 `Container:Directory` + legacy MicroVideo v1 +
 * Samsung `MotionPhoto_Data` + EOI/ftyp fallback) builder, verifier, and extractor.
 *
 * Matches `crates/livephoto-core/src/motion_photo.rs` byte-for-byte on build, and reads photos that use
 * one of these layouts.
 */
object MotionPhotoCodec {
    private val XMP_HEADER: ByteArray =
        ("http://ns.adobe.com/xap/1.0/\u0000").toByteArray(StandardCharsets.US_ASCII)
    private val SAMSUNG_MARKER: ByteArray =
        "MotionPhoto_Data".toByteArray(StandardCharsets.US_ASCII)
    private val FTYP_BYTES: ByteArray =
        "ftyp".toByteArray(StandardCharsets.US_ASCII)

    /**
     * Builds an Android Motion Photo `.jpg` compatible with BOTH Samsung Gallery (One UI SEFT
     * trailer: `MotionPhoto_Data` + `MotionPhoto_Version="mpv3"` + `SEFH`/`SEFT`) AND Google Photos /
     * Pixel (Google XMP v2 `Container:Directory` + legacy `GCamera:MicroVideo`). [BrandMarks] adds what other
     * galleries look for; that has not been tried on such phones.
     */
    @Throws(MotionPhotoException::class)
    fun build(
        jpegBytes: ByteArray,
        mp4Bytes: ByteArray,
        keyframeOffsetSec: Double = -1.0,
    ): ByteArray {
        if (jpegBytes.size < 4 || u8(jpegBytes[0]) != 0xFF || u8(jpegBytes[1]) != 0xD8) {
            throw MotionPhotoException.NotAJpeg()
        }
        if (mp4Bytes.size < 8) {
            throw MotionPhotoException.EmptyVideo()
        }

        val ptsUs = if (keyframeOffsetSec.isFinite() && keyframeOffsetSec >= 0.0) {
            (keyframeOffsetSec * 1_000_000.0).roundToLong()
        } else {
            -1L
        }

        val motionDataTagId = byteArrayOf(0x00, 0x00, 0x30, 0x0A)
        val motionVerTagId = byteArrayOf(0x00, 0x00, 0x31, 0x0A)
        val motionDataName = "MotionPhoto_Data".toByteArray(StandardCharsets.US_ASCII)
        val motionVerName = "MotionPhoto_Version".toByteArray(StandardCharsets.US_ASCII)
        val motionVerValue = "mpv3".toByteArray(StandardCharsets.US_ASCII)
        val sefhVersion = 107

        val imagePadding = 4 + 4 + motionDataName.size // 24
        val tag1Len = imagePadding + mp4Bytes.size
        val tag2Len = 4 + 4 + motionVerName.size + motionVerValue.size // 31
        val sefhBodyLen = 4 + 4 + 4 + 12 + 12 // 36
        val sefhTotalLen = sefhBodyLen + 4 + 4 // 44
        val xmpVideoLen = mp4Bytes.size + tag2Len + sefhTotalLen // V + 75

        val xmpXml = buildString {
            append("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"LivePhoto Studio\">")
            append("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">")
            append("<rdf:Description rdf:about=\"\" ")
            append("xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" ")
            append("xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" ")
            append("xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" ")
            append(BrandMarks.xmp(ptsUs, xmpVideoLen))
            append("GCamera:MotionPhoto=\"1\" ")
            append("GCamera:MotionPhotoVersion=\"1\" ")
            append("GCamera:MotionPhotoPresentationTimestampUs=\"$ptsUs\" ")
            append("GCamera:MicroVideo=\"1\" ")
            append("GCamera:MicroVideoVersion=\"1\" ")
            append("GCamera:MicroVideoOffset=\"$xmpVideoLen\" ")
            append("GCamera:MicroVideoPresentationTimestampUs=\"$ptsUs\">")
            append("<Container:Directory>")
            append("<rdf:Seq>")
            append("<rdf:li rdf:parseType=\"Resource\">")
            append("<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\" Item:Length=\"0\" Item:Padding=\"$imagePadding\"/>")
            append("</rdf:li>")
            append("<rdf:li rdf:parseType=\"Resource\">")
            append("<Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"$xmpVideoLen\" Item:Padding=\"0\"/>")
            append("</rdf:li>")
            append("</rdf:Seq>")
            append("</Container:Directory>")
            append("</rdf:Description>")
            append("</rdf:RDF>")
            append("</x:xmpmeta>")
        }

        val xmpXmlBytes = xmpXml.toByteArray(StandardCharsets.UTF_8)
        val payloadLen = XMP_HEADER.size + xmpXmlBytes.size
        val segmentLen = payloadLen + 2
        if (segmentLen > 0xFFFF) {
            throw MotionPhotoException.InvalidOffsets()
        }

        val (cleanedJpeg, insertPos) = stripExistingXmpAndFindInsert(BrandMarks.addExif(jpegBytes))

        val out = ByteArrayOutputStream(cleanedJpeg.size + 4 + payloadLen + tag1Len + tag2Len + sefhTotalLen)
        out.write(cleanedJpeg, 0, insertPos)
        out.write(0xFF)
        out.write(0xE1)
        out.write((segmentLen ushr 8) and 0xFF)
        out.write(segmentLen and 0xFF)
        out.write(XMP_HEADER)
        out.write(xmpXmlBytes)
        out.write(cleanedJpeg, insertPos, cleanedJpeg.size - insertPos)

        // Tag 1: MotionPhoto_Data
        out.write(motionDataTagId)
        writeLe32(out, motionDataName.size)
        out.write(motionDataName)
        out.write(mp4Bytes)

        // Tag 2: MotionPhoto_Version = "mpv3"
        out.write(motionVerTagId)
        writeLe32(out, motionVerName.size)
        out.write(motionVerName)
        out.write(motionVerValue)

        // SEFH directory + SEFT footer
        out.write("SEFH".toByteArray(StandardCharsets.US_ASCII))
        writeLe32(out, sefhVersion)
        writeLe32(out, 2)
        // Entry 1: MotionPhoto_Data
        out.write(motionDataTagId)
        writeLe32(out, tag1Len + tag2Len)
        writeLe32(out, tag1Len)
        // Entry 2: MotionPhoto_Version
        out.write(motionVerTagId)
        writeLe32(out, tag2Len)
        writeLe32(out, tag2Len)
        // SEFH body length + SEFT magic
        writeLe32(out, sefhBodyLen)
        out.write("SEFT".toByteArray(StandardCharsets.US_ASCII))

        return out.toByteArray()
    }

    /**
     * Verifies a Motion Photo `.jpg` and returns its JPEG/video byte sizes and presentation timestamp.
     * Supports Google XMP v2, legacy XMP v1, Samsung `MotionPhoto_Data`, and EOI + `ftyp` fallback.
     */
    @Throws(MotionPhotoException::class)
    fun verify(bytes: ByteArray): MotionPhotoInfo {
        val extracted = extract(bytes)
        return MotionPhotoInfo(
            jpegSize = extracted.jpegBytes.size,
            videoSize = extracted.videoBytes.size,
            presentationTimestampUs = extracted.presentationTimestampUs,
        )
    }

    /**
     * Non-throwing inspection helper for UI badges. Returns null if [bytes] is not a Motion Photo.
     */
    fun inspectOrNull(bytes: ByteArray): MotionPhotoInfo? =
        try {
            verify(bytes)
        } catch (_: MotionPhotoException) {
            null
        }

    /**
     * Extracts the still JPEG and embedded MP4 payload from an Android Motion Photo `.jpg`.
     */
    @Throws(MotionPhotoException::class)
    fun extract(bytes: ByteArray): ExtractedMotionPhoto {
        if (bytes.size < 4 || u8(bytes[0]) != 0xFF || u8(bytes[1]) != 0xD8) {
            throw MotionPhotoException.NotAJpeg()
        }

        val xmp = readXmpSegment(bytes)
        val presentationTimestampUs = xmp?.let { xml ->
            (
                extractXmlAttr(xml, "GCamera:MotionPhotoPresentationTimestampUs")
                    ?: extractXmlAttr(xml, "Camera:MotionPhotoPresentationTimestampUs")
                    ?: extractXmlAttr(xml, "GCamera:MicroVideoPresentationTimestampUs")
                    ?: extractXmlAttr(xml, "Camera:MicroVideoPresentationTimestampUs")
                )?.toLongOrNull()
        } ?: -1L

        // 1. Try explicit XMP offset (v2 Container:Item video/mp4 length, or v1 MicroVideoOffset).
        val xmpVideoLen = xmp?.let { xml ->
            extractXmpV2VideoLength(xml)
                ?: (
                    extractXmlAttr(xml, "GCamera:MicroVideoOffset")
                        ?: extractXmlAttr(xml, "Camera:MicroVideoOffset")
                    )?.toIntOrNull()
        }

        if (xmpVideoLen != null) {
            if (xmpVideoLen >= 16 && xmpVideoLen < bytes.size) {
                val videoStart = bytes.size - xmpVideoLen
                if (isValidFtypBox(bytes, videoStart)) {
                    val jpegEnd = trimJpegEnd(bytes, videoStart)
                    val videoEnd = trimSamsungSefTail(bytes, videoStart)
                    return ExtractedMotionPhoto(
                        jpegBytes = bytes.copyOfRange(0, jpegEnd),
                        videoBytes = bytes.copyOfRange(videoStart, videoEnd),
                        presentationTimestampUs = presentationTimestampUs,
                    )
                }
                // Narrow padding window tolerance for some OEM Motion Photo encoders.
                val scanLow = maxOf(4, videoStart - 64)
                val scanHigh = minOf(bytes.size - 16, videoStart + 64)
                for (candidate in scanLow..scanHigh) {
                    if (isValidFtypBox(bytes, candidate)) {
                        val jpegEnd = trimJpegEnd(bytes, candidate)
                        val videoEnd = trimSamsungSefTail(bytes, candidate)
                        return ExtractedMotionPhoto(
                            jpegBytes = bytes.copyOfRange(0, jpegEnd),
                            videoBytes = bytes.copyOfRange(candidate, videoEnd),
                            presentationTimestampUs = presentationTimestampUs,
                        )
                    }
                }
            }
        }

        // 2. Try Samsung's `MotionPhoto_Data` marker immediately preceding the MP4 stream.
        val samsungMarkerPos = lastIndexOfBytes(bytes, SAMSUNG_MARKER)
        if (samsungMarkerPos >= 0) {
            val videoStart = samsungMarkerPos + SAMSUNG_MARKER.size
            if (videoStart + 16 <= bytes.size && isValidFtypBox(bytes, videoStart)) {
                val jpegEnd = trimJpegEnd(bytes, samsungMarkerPos)
                val videoEnd = trimSamsungSefTail(bytes, videoStart)
                return ExtractedMotionPhoto(
                    jpegBytes = bytes.copyOfRange(0, jpegEnd),
                    videoBytes = bytes.copyOfRange(videoStart, videoEnd),
                    presentationTimestampUs = presentationTimestampUs,
                )
            }
        }

        // 3. Fallback: find an ISO BMFF `ftyp` box appended after a JPEG EOI (`FF D9`).
        val fallbackStart = findAppendedMp4AfterEoi(bytes)
        if (fallbackStart != null) {
            val jpegEnd = trimJpegEnd(bytes, fallbackStart)
            val videoEnd = trimSamsungSefTail(bytes, fallbackStart)
            return ExtractedMotionPhoto(
                jpegBytes = bytes.copyOfRange(0, jpegEnd),
                videoBytes = bytes.copyOfRange(fallbackStart, videoEnd),
                presentationTimestampUs = presentationTimestampUs,
            )
        }

        if (xmp == null) {
            throw MotionPhotoException.MissingXmp()
        } else {
            throw MotionPhotoException.InvalidVideoPayload()
        }
    }

    fun looksLikeIsoVideo(bytes: ByteArray): Boolean =
        bytes.size >= 16 && isValidFtypBox(bytes, 0)

    private fun stripExistingXmpAndFindInsert(jpeg: ByteArray): Pair<ByteArray, Int> {
        val out = ByteArrayOutputStream(jpeg.size)
        out.write(jpeg, 0, 2) // SOI (FF D8)
        var pos = 2
        var insertPos: Int? = null

        while (pos + 4 <= jpeg.size && u8(jpeg[pos]) == 0xFF) {
            val marker = u8(jpeg[pos + 1])
            if (marker == 0xDA || marker == 0xD9) {
                break
            }
            val segLen = (u8(jpeg[pos + 2]) shl 8) or u8(jpeg[pos + 3])
            val segEnd = pos + 2 + segLen
            if (segLen < 2 || segEnd > jpeg.size) {
                break
            }
            val bodyStart = pos + 4
            val bodyLen = segEnd - bodyStart
            if (marker == 0xE1 && bodyLen >= XMP_HEADER.size && matchesAt(jpeg, bodyStart, XMP_HEADER)) {
                if (insertPos == null) {
                    insertPos = out.size()
                }
                pos = segEnd
                continue
            }
            if (marker != 0xE0 && marker != 0xE1 && insertPos == null) {
                insertPos = out.size()
            }
            out.write(jpeg, pos, segEnd - pos)
            pos = segEnd
        }

        val finalInsert = insertPos ?: out.size()
        out.write(jpeg, pos, jpeg.size - pos)
        return out.toByteArray() to finalInsert
    }

    private fun readXmpSegment(bytes: ByteArray): String? {
        var pos = 2
        while (pos + 4 <= bytes.size && u8(bytes[pos]) == 0xFF) {
            val marker = u8(bytes[pos + 1])
            if (marker == 0xDA || marker == 0xD9) {
                break
            }
            val segLen = (u8(bytes[pos + 2]) shl 8) or u8(bytes[pos + 3])
            val segEnd = pos + 2 + segLen
            if (segLen < 2 || segEnd > bytes.size) {
                break
            }
            val bodyStart = pos + 4
            val bodyLen = segEnd - bodyStart
            if (marker == 0xE1 && bodyLen >= XMP_HEADER.size && matchesAt(bytes, bodyStart, XMP_HEADER)) {
                val xmlStart = bodyStart + XMP_HEADER.size
                return String(bytes, xmlStart, segEnd - xmlStart, StandardCharsets.UTF_8)
            }
            pos = segEnd
        }
        return null
    }

    private fun extractXmpV2VideoLength(xml: String): Int? {
        var offset = 0
        while (true) {
            val itemStart = xml.indexOf("<Container:Item", startIndex = offset)
            if (itemStart < 0) return null
            val tagEnd = xml.indexOf('>', startIndex = itemStart)
            if (tagEnd < 0) return null
            val tag = xml.substring(itemStart, tagEnd + 1)

            val mime = extractXmlAttr(tag, "Item:Mime")
            val semantic = extractXmlAttr(tag, "Item:Semantic")
            val isVideo = mime.equals("video/mp4", ignoreCase = true) ||
                mime.equals("video/quicktime", ignoreCase = true) ||
                semantic.equals("MotionPhoto", ignoreCase = true)

            if (isVideo) {
                val len = extractXmlAttr(tag, "Item:Length")?.toIntOrNull()
                if (len != null && len > 0) {
                    val padding = extractXmlAttr(tag, "Item:Padding")?.toIntOrNull() ?: 0
                    val total = len.toLong() + padding.toLong().coerceAtLeast(0L)
                    if (total <= Int.MAX_VALUE) {
                        return total.toInt()
                    }
                }
            }
            offset = tagEnd + 1
        }
    }

    private fun isValidFtypBox(bytes: ByteArray, offset: Int): Boolean {
        if (offset < 0 || offset + 16 > bytes.size) return false
        if (!matchesAt(bytes, offset + 4, FTYP_BYTES)) return false
        val boxSize = (u8(bytes[offset]).toLong() shl 24) or
            (u8(bytes[offset + 1]).toLong() shl 16) or
            (u8(bytes[offset + 2]).toLong() shl 8) or
            u8(bytes[offset + 3]).toLong()
        if (boxSize < 16L || boxSize > (bytes.size - offset).toLong()) return false
        for (i in 8 until 12) {
            val b = u8(bytes[offset + i])
            if (b !in 0x20..0x7E) return false
        }
        return true
    }

    private fun findAppendedMp4AfterEoi(bytes: ByteArray): Int? {
        var idx = 4
        while (idx + 12 <= bytes.size) {
            if (matchesAt(bytes, idx, FTYP_BYTES)) {
                val boxStart = idx - 4
                if (isValidFtypBox(bytes, boxStart) && containsEoi(bytes, boxStart)) {
                    return boxStart
                }
            }
            idx++
        }
        return null
    }

    private fun containsEoi(bytes: ByteArray, limitExclusive: Int): Boolean {
        val end = minOf(limitExclusive, bytes.size) - 1
        var i = 0
        while (i < end) {
            if (u8(bytes[i]) == 0xFF && u8(bytes[i + 1]) == 0xD9) {
                return true
            }
            i++
        }
        return false
    }

    private fun trimJpegEnd(bytes: ByteArray, upperBoundExclusive: Int): Int {
        val maxIdx = minOf(upperBoundExclusive, bytes.size) - 2
        var i = maxIdx
        while (i >= 0) {
            if (u8(bytes[i]) == 0xFF && u8(bytes[i + 1]) == 0xD9) {
                return i + 2
            }
            i--
        }
        return upperBoundExclusive
    }

    private fun extractXmlAttr(xml: String, attr: String): String? {
        for (quote in charArrayOf('"', '\'')) {
            val needle = "$attr=$quote"
            val idx = xml.indexOf(needle)
            if (idx >= 0) {
                val valueStart = idx + needle.length
                val valueEnd = xml.indexOf(quote, startIndex = valueStart)
                if (valueEnd >= valueStart) {
                    return xml.substring(valueStart, valueEnd).trim()
                }
            }
        }
        return null
    }

    private fun matchesAt(data: ByteArray, offset: Int, pattern: ByteArray): Boolean {
        if (offset < 0 || offset + pattern.size > data.size) return false
        for (i in pattern.indices) {
            if (data[offset + i] != pattern[i]) return false
        }
        return true
    }

    private fun lastIndexOfBytes(data: ByteArray, pattern: ByteArray): Int {
        if (pattern.isEmpty() || pattern.size > data.size) return -1
        for (i in (data.size - pattern.size) downTo 0) {
            if (matchesAt(data, i, pattern)) return i
        }
        return -1
    }

    private fun writeLe32(out: ByteArrayOutputStream, value: Int) {
        out.write(value and 0xFF)
        out.write((value ushr 8) and 0xFF)
        out.write((value ushr 16) and 0xFF)
        out.write((value ushr 24) and 0xFF)
    }

    private fun readLe32(bytes: ByteArray, offset: Int): Int =
        u8(bytes[offset]) or
            (u8(bytes[offset + 1]) shl 8) or
            (u8(bytes[offset + 2]) shl 16) or
            (u8(bytes[offset + 3]) shl 24)

    private fun trimSamsungSefTail(bytes: ByteArray, videoStart: Int): Int {
        val len = bytes.size
        if (len < 16) return len
        if (bytes[len - 4] != 'S'.code.toByte() ||
            bytes[len - 3] != 'E'.code.toByte() ||
            bytes[len - 2] != 'F'.code.toByte() ||
            bytes[len - 1] != 'T'.code.toByte()
        ) {
            return len
        }
        val sefhLen = readLe32(bytes, len - 8)
        val sefhStart = len - 8 - sefhLen
        if (sefhLen < 12 || sefhStart < 0 || sefhStart + 12 > len - 8) return len
        if (bytes[sefhStart] != 'S'.code.toByte() ||
            bytes[sefhStart + 1] != 'E'.code.toByte() ||
            bytes[sefhStart + 2] != 'F'.code.toByte() ||
            bytes[sefhStart + 3] != 'H'.code.toByte()
        ) {
            return len
        }
        val entryCount = readLe32(bytes, sefhStart + 8)
        for (i in 0 until entryCount) {
            val entry = sefhStart + 12 + i * 12
            if (entry + 12 > len - 8) break
            if (u8(bytes[entry]) == 0x00 &&
                u8(bytes[entry + 1]) == 0x00 &&
                u8(bytes[entry + 2]) == 0x30 &&
                u8(bytes[entry + 3]) == 0x0A
            ) {
                val backOffset = readLe32(bytes, entry + 4)
                val tagLen = readLe32(bytes, entry + 8)
                val tagStart = sefhStart - backOffset
                val tagEnd = tagStart + tagLen
                if (tagStart >= 0 && videoStart >= tagStart && tagEnd > videoStart && tagEnd <= sefhStart) {
                    return tagEnd
                }
            }
        }
        return len
    }

    private fun u8(b: Byte): Int = b.toInt() and 0xFF
}
