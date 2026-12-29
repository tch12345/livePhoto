package com.livephotostudio.bridge.codec

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Date

class JpegDatesTest {
    /** A JPEG whose EXIF holds a date, an original date and its time zone. */
    private fun datedJpeg(order: ByteOrder): ByteArray {
        val texts = "2019:05:04 03:02:01\u00002019:05:04 03:02:01\u0000+01:00\u0000".toByteArray(Charsets.US_ASCII)
        val tiff = ByteBuffer.allocate(68 + texts.size).order(order)
        fun entry(tag: Int, kind: Int, count: Int, value: Int) {
            tiff.putShort(tag.toShort()).putShort(kind.toShort()).putInt(count).putInt(value)
        }
        tiff.put((if (order == ByteOrder.LITTLE_ENDIAN) "II" else "MM").toByteArray()).putShort(42).putInt(8).putShort(2)
        entry(0x0132, 2, 20, 68)
        entry(0x8769, 4, 1, 38)
        tiff.putInt(0).putShort(2)
        entry(0x9003, 2, 20, 88)
        entry(0x9011, 2, 7, 108)
        tiff.putInt(0).put(texts)
        val size = tiff.capacity() + 8
        return byteArrayOf(-1, 0xD8.toByte(), -1, 0xE1.toByte(), (size shr 8).toByte(), size.toByte()) +
            "Exif\u0000\u0000".toByteArray() + tiff.array() + byteArrayOf(-1, 0xD9.toByte())
    }

    @Test
    fun aReceivedPhotoGetsTheDateItArrived() {
        for (order in listOf(ByteOrder.LITTLE_ENDIAN, ByteOrder.BIG_ENDIAN)) {
            val file = File.createTempFile("dates", ".jpg")
            val before = datedJpeg(order)
            file.writeBytes(before)
            JpegDates.setToNow(file, Date(1_798_448_400_000L))
            val text = String(file.readBytes(), Charsets.US_ASCII)
            assertEquals(before.size.toLong(), file.length())
            assertEquals(text, 3, text.split("2026:12:2").size)
            assertFalse(text, "2019" in text)
            file.delete()
        }
    }

    @Test
    fun damagedOrMissingExifChangesNothing() {
        val whole = datedJpeg(ByteOrder.LITTLE_ENDIAN)
        for (length in 0 until whole.size) JpegDates.set(whole.copyOf(length), "2026:12:28 17:00:00", "+08:00")
        assertFalse(JpegDates.set(byteArrayOf(-1, 0xD8.toByte(), -1, 0xD9.toByte()), "2026:12:28 17:00:00", "+08:00"))
        assertTrue(JpegDates.set(whole, "2026:12:28 17:00:00", "+08:00"))
    }
}
