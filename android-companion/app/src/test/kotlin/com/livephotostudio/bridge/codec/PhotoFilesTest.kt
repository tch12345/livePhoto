package com.livephotostudio.bridge.codec

import com.livephotostudio.bridge.domain.SourceInfo
import com.livephotostudio.core.PhotoFileException
import com.livephotostudio.core.inspectMotionPhoto
import com.livephotostudio.core.isPlainMp4
import com.livephotostudio.core.setPhotoDates
import com.livephotostudio.core.splitMotionPhoto
import com.livephotostudio.core.writeMotionPhoto
import java.io.File
import java.util.Date
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** That the app and the Rust core understand each other about photo files. The bytes themselves are tested in Rust. */
class PhotoFilesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val jpeg = byteArrayOf(-1, 0xD8.toByte(), -1, 0xDA.toByte(), 0, 2, 9, 9, 9, -1, 0xD9.toByte())
    private val mp4 = byteArrayOf(0, 0, 0, 20) + "ftypisom".toByteArray() + byteArrayOf(0, 0, 2, 0) + "isom".toByteArray()

    private fun file(name: String, bytes: ByteArray? = null) = File(folder.root, name).apply { bytes?.let(::writeBytes) }

    private fun made(photo: ByteArray = jpeg, video: ByteArray = mp4): File = file("made.jpg").also {
        writeMotionPhoto(file("photo.jpg", photo).path, file("video.mp4", video).path, 1.875, null, it.path)
    }

    @Test
    fun aPhotoIsWrittenReadAndSplit() {
        val made = made()
        val found = inspectMotionPhoto(made.path)
        assertEquals(mp4.size.toULong(), found.videoSize)
        assertEquals(1_875_000L, found.presentationTimestampUs)
        assertTrue(String(made.readBytes(), Charsets.ISO_8859_1).endsWith("SEFT"))

        val (still, video) = file("still.jpg") to file("found.mp4")
        assertEquals(found, splitMotionPhoto(made.path, still.path, video.path))
        assertArrayEquals(mp4, video.readBytes())
        assertTrue(isPlainMp4(video.path))
        assertThrows(PhotoFileException.NotAMotionPhoto::class.java) { inspectMotionPhoto(still.path) }
    }

    @Test
    fun wrongFilesAreRefusedAndLeaveNothing() {
        assertThrows(PhotoFileException.NotAJpeg::class.java) { made(photo = "PNG".toByteArray()) }
        assertFalse(file("made.jpg").exists())
        assertThrows(PhotoFileException::class.java) { made(video = "NOT_AN_MP4_BOX_DATA".toByteArray()) }
        assertFalse(file("made.jpg").exists())
        assertThrows(PhotoFileException.NotAMotionPhoto::class.java) { inspectMotionPhoto(file("plain.jpg", jpeg).path) }
        assertThrows(PhotoFileException.File::class.java) { inspectMotionPhoto(file("missing.jpg").path) }
    }

    @Test
    fun aSavedPhotoIsDatedToday() {
        val made = made(photo = PhotoExif.adding(SourceInfo(make = "Google"), jpeg, Date(1_798_448_400_000L)))
        setPhotoDates(made.path, photoDates(Date(1_861_920_000_000L))) // 1 January 2029
        val text = String(made.readBytes(), Charsets.ISO_8859_1)
        assertFalse("2026:12" in text)
        assertTrue("2029:01:01" in text || "2028:12:31" in text)
        assertEquals(mp4.size.toULong(), inspectMotionPhoto(made.path).videoSize)
    }
}
