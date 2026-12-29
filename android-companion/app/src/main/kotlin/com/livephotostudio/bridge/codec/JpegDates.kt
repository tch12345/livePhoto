package com.livephotostudio.bridge.codec

import java.io.File
import java.io.RandomAccessFile
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Sets the dates inside a JPEG. Galleries sort by them, so a photo that just arrived would otherwise be hidden between old
 * ones. Without such dates a gallery uses the time of the file. The same as `set_jpeg_dates` in crates/livephoto-core.
 */
object JpegDates {
    /** EXIF is one of the first segments, and none is longer than 64 KB. */
    private const val HEAD_BYTES = 256 * 1024

    fun setToNow(file: File, now: Date = Date()) {
        RandomAccessFile(file, "rw").use { open ->
            val head = ByteArray(minOf(open.length(), HEAD_BYTES.toLong()).toInt())
            open.readFully(head)
            val date = SimpleDateFormat("yyyy:MM:dd HH:mm:ss", Locale.US).format(now)
            if (set(head, date, SimpleDateFormat("XXX", Locale.US).format(now).replace("Z", "+00:00"))) {
                open.seek(0)
                open.write(head)
            }
        }
    }

    /** [date] is `yyyy:MM:dd HH:mm:ss`, [offset] `+08:00`. Every value keeps its length. Returns whether one changed. */
    fun set(jpeg: ByteArray, date: String, offset: String): Boolean {
        val tiff = exifStart(jpeg) ?: return false
        val little = jpeg.getOrNull(tiff) == 'I'.code.toByte()
        fun read(at: Long, size: Int): Long? {
            if (at < 0 || at + size > jpeg.size) return null
            return (0 until size).fold(0L) { sum, index ->
                sum shl 8 or (jpeg[(at + if (little) size - 1 - index else index).toInt()].toLong() and 0xFF)
            }
        }
        val directories = ArrayList<Long>()
        read(tiff + 4L, 4)?.let { directories += it }
        var changed = false
        var visited = 0
        while (visited < directories.size && visited < 4) {
            val start = tiff + directories[visited++]
            for (entry in 0 until (read(start, 2) ?: 0L)) {
                val at = start + 2 + entry * 12
                val tag = read(at, 2) ?: break
                val count = read(at + 4, 4) ?: break
                val value = read(at + 8, 4) ?: break
                val text = when (tag) {
                    0x8769L -> {
                        directories += value
                        continue
                    }
                    0x0132L, 0x9003L, 0x9004L -> date
                    in 0x9010L..0x9012L -> offset
                    else -> continue
                }
                if (count == text.length + 1L && tiff + value + text.length <= jpeg.size) {
                    text.toByteArray(Charsets.US_ASCII).copyInto(jpeg, (tiff + value).toInt())
                    changed = true
                }
            }
        }
        return changed
    }

    /** Where the TIFF data of the EXIF segment begins. */
    internal fun exifStart(jpeg: ByteArray): Int? {
        fun byte(at: Int) = jpeg.getOrNull(at)?.toInt()?.and(0xFF)
        var at = 2
        while (byte(at) == 0xFF) {
            val marker = byte(at + 1) ?: return null
            if (marker == 0xDA) return null
            if (marker == 0xE1 && at + 10 <= jpeg.size && String(jpeg, at + 4, 6, Charsets.US_ASCII) == "Exif\u0000\u0000") return at + 10
            at += 2 + (byte(at + 2) ?: return null) * 256 + (byte(at + 3) ?: return null)
        }
        return null
    }
}
