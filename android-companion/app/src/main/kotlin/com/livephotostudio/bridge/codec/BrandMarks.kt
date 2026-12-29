package com.livephotostudio.bridge.codec

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * What the galleries of Xiaomi, OPPO and vivo look for besides Google's fields. The same bytes as in
 * crates/livephoto-core, tested with `spec/android-brands.json`, which says where the names come from.
 * No such phone has confirmed them yet.
 */
object BrandMarks {
    private const val EXIF = 0x8769
    private const val XIAOMI = 0x8897
    private const val COMMENT = 0x9286
    private val OPPO = "ASCII\u0000\u0000\u0000oplus_8388608".toByteArray(Charsets.US_ASCII)
    private val EXIF_HEADER = "Exif\u0000\u0000".toByteArray(Charsets.US_ASCII)

    /** The marks of OPPO (`OpCamera`) and vivo (`VCamera`) for the XMP description. */
    fun xmp(ptsUs: Long, videoLength: Int): String =
        "xmlns:OpCamera=\"http://ns.oplus.com/photos/1.0/camera/\" " +
            "xmlns:VCamera=\"http://ns.vivo.com/photos/1.0/camera/\" " +
            "OpCamera:MotionPhotoPrimaryPresentationTimestampUs=\"$ptsUs\" " +
            "OpCamera:MotionPhotoOwner=\"oplus\" " +
            "OpCamera:OLivePhotoVersion=\"2\" " +
            "OpCamera:VideoLength=\"$videoLength\" " +
            "VCamera:VMotionPhotoVersion=\"1\" " +
            "VCamera:VMotionPhotoSource=\"1\" " +
            "VCamera:VMediaKitVersion=\"1\" "

    /**
     * Adds the EXIF marks of Xiaomi (tag 0x8897) and OPPO (a comment) to a JPEG. A comment that is there stays.
     * A photo whose EXIF cannot be read or would become too long is returned as it was.
     */
    fun addExif(jpeg: ByteArray): ByteArray {
        val start = JpegDates.exifStart(jpeg)
        val from: Int
        val to: Int
        val before: ByteArray
        if (start == null) {
            from = 2
            to = 2
            before = byteArrayOf(0x4D, 0x4D, 0, 0x2A, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0)
        } else {
            from = start - 10
            to = start - 8 + (jpeg[start - 8].toInt() and 0xFF) * 256 + (jpeg[start - 7].toInt() and 0xFF)
            if (to < start || to > jpeg.size) return jpeg
            before = jpeg.copyOfRange(start, to)
        }
        val tiff = withTags(before) ?: return jpeg
        val size = tiff.size + 8
        if (size > 0xFFFF) return jpeg
        return jpeg.copyOfRange(0, from) + byteArrayOf(-1, 0xE1.toByte(), (size shr 8).toByte(), size.toByte()) +
            EXIF_HEADER + tiff + jpeg.copyOfRange(to, jpeg.size)
    }

    private class Directory(val entries: List<ByteArray>, val next: ByteArray)

    /** Everything that is there keeps its place. Changed directories are written again at the end. */
    private fun withTags(before: ByteArray): ByteArray? {
        val order = if (before.size >= 2 && before[0] == 'I'.code.toByte() && before[1] == 'I'.code.toByte()) {
            ByteOrder.LITTLE_ENDIAN
        } else {
            ByteOrder.BIG_ENDIAN
        }
        var tiff = before
        fun number(bytes: ByteArray, at: Int, size: Int): Long? {
            if (at < 0 || at > bytes.size - size) return null
            val open = ByteBuffer.wrap(bytes, at, size).order(order)
            return if (size == 2) open.short.toLong() and 0xFFFF else open.int.toLong() and 0xFFFFFFFFL
        }
        fun long(value: Int): ByteArray = ByteBuffer.allocate(4).order(order).putInt(value).array()
        fun tag(entry: ByteArray) = number(entry, 0, 2)!!.toInt()
        fun directory(at: Long): Directory? {
            if (at > tiff.size) return null
            val start = at.toInt()
            val end = start + 2 + (number(tiff, start, 2) ?: return null).toInt() * 12
            if (end + 4 > tiff.size) return null
            return Directory((start + 2 until end step 12).map { tiff.copyOfRange(it, it + 12) }, tiff.copyOfRange(end, end + 4))
        }
        fun entry(tag: Int, kind: Int, count: Int, value: ByteArray): ByteArray =
            ByteBuffer.allocate(12).order(order).putShort(tag.toShort()).putShort(kind.toShort()).putInt(count).put(value).array()
        fun written(entries: List<ByteArray>, next: ByteArray): ByteArray =
            ByteBuffer.allocate(2 + entries.size * 12 + 4).order(order).putShort(entries.size.toShort())
                .also { out -> entries.sortedBy(::tag).forEach { out.put(it) } }.put(next).array()

        val first = number(tiff, 4, 4) ?: return null
        val main = directory(first) ?: return null
        val pointer = main.entries.indexOfFirst { tag(it) == EXIF }
        val found = if (pointer < 0) {
            Directory(emptyList(), ByteArray(4))
        } else {
            directory(number(main.entries[pointer], 8, 4)!!) ?: return null
        }
        val exif = found.entries.toMutableList()
        if (tiff.size % 2 == 1) tiff += 0
        if (exif.none { tag(it) == XIAOMI }) exif += entry(XIAOMI, 1, 1, byteArrayOf(1, 0, 0, 0))
        if (exif.none { tag(it) == COMMENT }) {
            exif += entry(COMMENT, 7, OPPO.size, long(tiff.size))
            tiff += OPPO
            if (OPPO.size % 2 == 1) tiff += 0
        }
        val exifAt = long(tiff.size)
        tiff += written(exif, found.next)
        if (pointer >= 0) {
            exifAt.copyInto(tiff, first.toInt() + 2 + pointer * 12 + 8)
        } else {
            long(tiff.size).copyInto(tiff, 4)
            tiff += written(main.entries + entry(EXIF, 4, 1, exifAt), main.next)
        }
        return tiff
    }

    private val SWITCHES = Regex(
        "(?:Camera:MotionPhoto|Camera:MicroVideo|OpCamera:OLivePhotoVersion|VCamera:VMotionPhotoVersion|VCamera:VMotionPhotoSource)" +
            "\\s*=\\s*[\"']([0-9])[\"']",
    )

    private val OPPO_COMMENT = Regex("ASCII\u0000\u0000\u0000oplus_[0-9]*")

    /**
     * The photo of a moving photo as an ordinary one: every mark that says it moves is switched off. All bytes keep
     * their place, so a brightness map behind the picture still fits.
     */
    fun switchedOff(jpeg: ByteArray): ByteArray {
        val made = jpeg.copyOf()
        var at = 2
        fun byte(index: Int) = made[index].toInt() and 0xFF
        while (at + 4 <= made.size && byte(at) == 0xFF && byte(at + 1) != 0xDA && byte(at + 1) != 0xD9) {
            val end = at + 2 + byte(at + 2) * 256 + byte(at + 3)
            if (end < at + 4 || end > made.size) break
            if (byte(at + 1) == 0xE1) {
                val text = String(made, at + 4, end - at - 4, Charsets.ISO_8859_1)
                if (text.startsWith("http://ns.adobe.com/xap/1.0/")) {
                    for (found in SWITCHES.findAll(text)) made[at + 4 + found.groups[1]!!.range.first] = '0'.code.toByte()
                }
                if (text.startsWith("Exif\u0000\u0000")) {
                    OPPO_COMMENT.find(text)?.let { made.fill(0, at + 4 + it.range.first + 8, at + 5 + it.range.last) }
                    clearXiaomi(made, at + 10)
                }
            }
            at = end
        }
        return made
    }

    private fun clearXiaomi(jpeg: ByteArray, tiff: Int) {
        val order = if (jpeg.getOrNull(tiff) == 'I'.code.toByte()) ByteOrder.LITTLE_ENDIAN else ByteOrder.BIG_ENDIAN
        val open = ByteBuffer.wrap(jpeg).order(order)
        /** The place of the entry with a tag, in the directory whose place is stored at [pointerAt]. */
        fun find(pointerAt: Long, tag: Int): Long? {
            if (pointerAt < 0 || pointerAt + 4 > jpeg.size) return null
            val start = tiff + (open.getInt(pointerAt.toInt()).toLong() and 0xFFFFFFFFL)
            if (start + 2 > jpeg.size) return null
            val count = open.getShort(start.toInt()).toInt() and 0xFFFF
            return (0 until count).map { start + 2 + it * 12 }.firstOrNull {
                it + 12 <= jpeg.size && open.getShort(it.toInt()).toInt() and 0xFFFF == tag
            }
        }
        val exif = find(tiff + 4L, EXIF) ?: return
        find(exif + 8, XIAOMI)?.let { jpeg[(it + 8).toInt()] = 0 }
    }
}
