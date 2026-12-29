package com.livephotostudio.bridge.codec

import java.io.File
import java.util.Date
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BrandMarksTest {
    private val spec = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "spec/android-brands.json") }.first { it.isFile }.readText()

    private val rest = byteArrayOf(-1, 0xDA.toByte(), 0, 2, 1, 2, 3, -1, 0xD9.toByte())
    private val mp4 = byteArrayOf(0, 0, 0, 20) + "ftypisom".toByteArray() + byteArrayOf(0, 0, 2, 0) + "isom".toByteArray()

    private fun bytes(hex: String) = hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    private fun photo(tiff: ByteArray): ByteArray {
        val size = tiff.size + 8
        val segment = if (tiff.isEmpty()) {
            tiff
        } else {
            byteArrayOf(-1, 0xE1.toByte(), (size shr 8).toByte(), size.toByte()) + "Exif\u0000\u0000".toByteArray() + tiff
        }
        return byteArrayOf(-1, 0xD8.toByte()) + segment + rest
    }

    private val examples = Regex("\"name\":\\s*\"([^\"]*)\",\\s*\"before\":\\s*\"([0-9a-f]*)\",\\s*\"after\":\\s*\"([0-9a-f]*)\"")
        .findAll(spec).map { it.destructured }.toList()

    @Test
    fun exifMarks_areTheSharedBytes() {
        assertEquals(Regex("\"before\":").findAll(spec).count(), examples.size)
        assertEquals(4, examples.size)
        for ((name, before, after) in examples) {
            assertArrayEquals(name, photo(bytes(after)), BrandMarks.addExif(photo(bytes(before))))
        }
    }

    @Test
    fun xmpMarks_areTheSharedText() {
        val wanted = Regex("\"xmp\":\\s*\"((?:\\\\.|[^\"\\\\])*)\"").find(spec)!!.groupValues[1].replace("\\\"", "\"")
        assertEquals(wanted.replace("{pts}", "1900000").replace("{length}", "1234"), BrandMarks.xmp(1_900_000, 1234))
    }

    @Test
    fun aDamagedPhotoIsLeftAlone() {
        val broken = byteArrayOf(-1, 0xD8.toByte(), -1, 0xE1.toByte(), 0, 16) + "Exif\u0000\u0000II*\u0000".toByteArray() +
            byteArrayOf(-1, -1, 0, 0) + rest
        assertArrayEquals(broken, BrandMarks.addExif(broken))
        val whole = photo(bytes(examples[1].component2()))
        for (length in 2 until whole.size) BrandMarks.addExif(whole.copyOf(length))
        for (length in 2 until whole.size) BrandMarks.switchedOff(whole.copyOf(length))
    }

    @Test
    fun aBuiltPhoto_keepsTheSamsungTrailerAndTheLengths() {
        for ((name, before, _) in examples) {
            val made = MotionPhotoCodec.build(photo(bytes(before)), mp4, 1.9)
            val text = String(made, Charsets.ISO_8859_1)
            assertTrue(name, "GCamera:MicroVideoOffset=\"${mp4.size + 75}\"" in text)
            assertTrue(name, "Item:Semantic=\"MotionPhoto\" Item:Length=\"${mp4.size + 75}\"" in text)
            assertTrue(name, "OpCamera:VideoLength=\"${mp4.size + 75}\"" in text)
            assertTrue(name, text.endsWith("SEFT"))
            assertArrayEquals(name, mp4, made.copyOfRange(made.size - mp4.size - 75, made.size - 75))
            val found = MotionPhotoCodec.extract(made)
            assertArrayEquals(name, mp4, found.videoBytes)
            assertEquals(name, 1_900_000L, found.presentationTimestampUs)
        }
    }

    @Test
    fun theDatesCanStillBeSetAfterwards() {
        // The second example holds the date of a recording.
        val made = MotionPhotoCodec.build(photo(bytes(examples[1].component2())), mp4, 1.9)
        val file = File.createTempFile("brands", ".jpg")
        try {
            file.writeBytes(made)
            JpegDates.setToNow(file, Date(1_861_920_000_000L)) // 1 January 2029
            val after = file.readBytes()
            assertEquals(made.size, after.size)
            assertTrue(String(made, Charsets.ISO_8859_1).contains("2026:12:29 10:00:00"))
            assertFalse(String(after, Charsets.ISO_8859_1).contains("2026:12:29 10:00:00"))
            assertArrayEquals(mp4, MotionPhotoCodec.extract(after).videoBytes)
        } finally {
            file.delete()
        }
    }

    @Test
    fun anOrdinaryCopy_saysNothingAboutMotion() {
        for ((name, before, _) in examples) {
            val made = MotionPhotoCodec.build(photo(bytes(before)), mp4, 1.9)
            val still = MotionPhotoCodec.extract(made).jpegBytes
            val plain = BrandMarks.switchedOff(still)
            assertEquals(name, still.size, plain.size)
            assertNull(name, MotionPhotoCodec.inspectOrNull(plain))
            assertNotNull(name, MotionPhotoCodec.inspectOrNull(made))
            val text = String(plain, Charsets.ISO_8859_1)
            for (mark in listOf("MotionPhoto=\"1\"", "MicroVideo=\"1\"", "OLivePhotoVersion=\"2\"", "VMotionPhotoVersion=\"1\"", "oplus_")) {
                assertFalse("$name $mark", mark in text)
            }
            val start = JpegDates.exifStart(plain)!!
            val old = JpegDates.exifStart(still)!!
            // Only the value of Xiaomi's tag changed in its entry, for both byte orders.
            val at = (old until still.size - 12).first {
                val tag = (still[it].toInt() and 0xFF) to (still[it + 1].toInt() and 0xFF)
                (tag == (0x88 to 0x97) || tag == (0x97 to 0x88)) && still[it + 8] == 1.toByte()
            }
            assertEquals(old, start)
            assertEquals(name, 0, plain[at + 8].toInt())
            if ("comment of its own" in name) assertTrue("Hell" in text)
        }
    }
}
