package com.livephotostudio.bridge.codec

import com.livephotostudio.bridge.domain.Place
import com.livephotostudio.bridge.domain.SourceInfo
import com.livephotostudio.core.PhotoDates
import com.livephotostudio.core.PhotoFileException
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/** A moment the way EXIF writes it. */
fun photoDates(now: Date = Date()) = PhotoDates(
    SimpleDateFormat("yyyy:MM:dd HH:mm:ss", Locale.US).format(now),
    SimpleDateFormat("XXX", Locale.US).format(now).replace("Z", "+00:00"),
)

/**
 * Writes the place and camera of the video into the EXIF data of a photo, the same as `exif_apple.rs` on Windows.
 * The date is always the date of the photo itself: galleries sort by it, and an old one would hide the new photo.
 */
object PhotoExif {
    private const val TEXT = 2
    private const val SHORT = 3
    private const val LONG = 4
    private const val RATIONAL = 5

    private class Entry(val tag: Int, val kind: Int, val count: Int, val bytes: ByteArray)

    /** Returns [jpeg] with new EXIF data right after its start, or unchanged when nothing is known. */
    fun adding(info: SourceInfo, jpeg: ByteArray, now: Date = Date()): ByteArray {
        if (info.isEmpty) return jpeg
        if (jpeg.size < 4 || jpeg[0] != 0xFF.toByte() || jpeg[1] != 0xD8.toByte()) throw PhotoFileException.NotAJpeg()
        val segment = segment(info, now)
        val out = ByteArrayOutputStream(jpeg.size + segment.size)
        out.write(jpeg, 0, 2)
        out.write(segment)
        var at = 2
        fun byte(index: Int) = jpeg[index].toInt() and 0xFF
        while (at + 4 <= jpeg.size && byte(at) == 0xFF && byte(at + 1) != 0xDA && byte(at + 1) != 0xD9) {
            val size = 2 + byte(at + 2) * 256 + byte(at + 3)
            if (size < 4 || at + size > jpeg.size) break
            val isExif = byte(at + 1) == 0xE1 && size >= 10 && String(jpeg, at + 4, 6, Charsets.ISO_8859_1) == "Exif\u0000\u0000"
            if (!isExif) out.write(jpeg, at, size)
            at += size
        }
        out.write(jpeg, at, jpeg.size - at)
        return out.toByteArray()
    }

    private fun segment(info: SourceInfo, now: Date): ByteArray {
        val (date, offset) = photoDates(now)
        val exif = listOf(
            Entry(0x9000, 7, 4, "0232".toByteArray()),
            text(0x9003, date),
            text(0x9004, date),
            text(0x9010, offset),
            text(0x9011, offset),
            text(0x9012, offset),
        )
        val gps = info.place?.let { gpsEntries(it) }
        fun main(exifAt: Int, gpsAt: Int) = directory(
            8,
            listOfNotNull(
                info.make?.let { text(0x010F, it) },
                info.model?.let { text(0x0110, it) },
                Entry(0x0112, SHORT, 1, byteArrayOf(0, 1)), // upright
                text(0x0132, date),
                long(0x8769, exifAt),
                gps?.let { long(0x8825, gpsAt) },
            ),
        )
        val exifAt = 8 + main(0, 0).size // the length does not depend on the places
        val exifBytes = directory(exifAt, exif)
        val gpsAt = exifAt + exifBytes.size
        val tiff = byteArrayOf(0x4D, 0x4D, 0, 42, 0, 0, 0, 8) + main(exifAt, gpsAt) + exifBytes +
            (gps?.let { directory(gpsAt, it) } ?: ByteArray(0))
        val size = 2 + 6 + tiff.size
        return byteArrayOf(-1, 0xE1.toByte(), (size shr 8).toByte(), size.toByte()) +
            "Exif\u0000\u0000".toByteArray(Charsets.ISO_8859_1) + tiff
    }

    /** A big-endian directory at [start], then the values that do not fit into its entries, which are in the order of their tags. */
    private fun directory(start: Int, entries: List<Entry>): ByteArray {
        val table = ByteBuffer.allocate(2 + entries.size * 12 + 4)
        val values = ByteArrayOutputStream()
        table.putShort(entries.size.toShort())
        for (entry in entries) {
            table.putShort(entry.tag.toShort()).putShort(entry.kind.toShort()).putInt(entry.count)
            if (entry.bytes.size <= 4) {
                table.put(entry.bytes.copyOf(4))
            } else {
                table.putInt(start + table.capacity() + values.size())
                values.write(entry.bytes)
                if (values.size() % 2 == 1) values.write(0)
            }
        }
        return table.array() + values.toByteArray() // the table ends with 0: no next directory
    }

    private fun text(tag: Int, value: String): Entry {
        val bytes = value.toByteArray(Charsets.UTF_8) + 0
        return Entry(tag, TEXT, bytes.size, bytes)
    }

    private fun long(tag: Int, value: Int) = Entry(tag, LONG, 1, ByteBuffer.allocate(4).putInt(value).array())

    private fun rationals(tag: Int, vararg parts: Pair<Int, Int>): Entry {
        val bytes = ByteBuffer.allocate(parts.size * 8)
        for ((top, bottom) in parts) bytes.putInt(top).putInt(bottom)
        return Entry(tag, RATIONAL, parts.size, bytes.array())
    }

    private fun gpsEntries(place: Place): List<Entry> {
        fun degrees(tag: Int, value: Double): Entry {
            val units = (abs(value) * 36_000_000).roundToLong() // 1/10000 of a second
            return rationals(
                tag,
                (units / 36_000_000).toInt() to 1,
                (units / 600_000 % 60).toInt() to 1,
                (units % 600_000).toInt() to 10_000,
            )
        }
        return listOfNotNull(
            Entry(0x0000, 1, 4, byteArrayOf(2, 3, 0, 0)),
            text(0x0001, if (place.latitude < 0) "S" else "N"),
            degrees(0x0002, place.latitude),
            text(0x0003, if (place.longitude < 0) "W" else "E"),
            degrees(0x0004, place.longitude),
            place.altitude?.let { Entry(0x0005, 1, 1, byteArrayOf(if (it < 0) 1 else 0)) },
            place.altitude?.let { rationals(0x0006, (abs(it) * 100).roundToInt() to 100) },
        )
    }
}
