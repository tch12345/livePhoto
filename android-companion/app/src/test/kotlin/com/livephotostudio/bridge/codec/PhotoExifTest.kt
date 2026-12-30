package com.livephotostudio.bridge.codec

import com.livephotostudio.bridge.domain.Place
import com.livephotostudio.bridge.domain.SourceInfo
import com.livephotostudio.core.PhotoDates
import com.livephotostudio.core.setPhotoDates
import com.livephotostudio.core.writeMotionPhoto
import kotlin.io.path.createTempDirectory
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.ByteBuffer
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** What the app makes of a cover and a video. */
internal fun movingPhoto(cover: ByteArray, video: ByteArray, mainFrameSec: Double): ByteArray {
    val folder = createTempDirectory("photo").toFile()
    try {
        val (photo, movie, made) = listOf("photo.jpg", "video.mp4", "made.jpg").map { File(folder, it) }
        photo.writeBytes(cover)
        movie.writeBytes(video)
        writeMotionPhoto(photo.path, movie.path, mainFrameSec, null, made.path)
        return made.readBytes()
    } finally {
        folder.deleteRecursively()
    }
}

class PhotoExifTest {
    private val jfif = byteArrayOf(-1, 0xE0.toByte(), 0, 16) + "JFIF\u0000".toByteArray() + ByteArray(9)
    private val table = byteArrayOf(-1, 0xDB.toByte(), 0, 5, 1, 2, 3)
    private val picture = byteArrayOf(-1, 0xDA.toByte(), 0, 2, 9, 9, 9, -1, 0xD9.toByte())
    private val start = byteArrayOf(-1, 0xD8.toByte())
    private val jpeg = start + jfif + table + picture
    private val now = Date(1_798_448_400_000L)
    private val sydney = SourceInfo(Place(-33.8568, 151.2153, -4.5), "Google", "Pixel 9")

    /** Every entry of the EXIF data by its tag: texts as they are, numbers as a list. */
    private fun read(photo: ByteArray): Map<Int, Any> {
        assertEquals("Exif\u0000\u0000", String(photo, 6, 6, Charsets.ISO_8859_1))
        val size = ByteBuffer.wrap(photo).getShort(4).toInt() and 0xFFFF
        val tiff = ByteBuffer.wrap(photo.copyOfRange(12, 4 + size))
        assertEquals(0x4D4D002A, tiff.getInt(0))
        val found = LinkedHashMap<Int, Any>()
        fun directory(at: Int) {
            var last = -1
            for (index in 0 until tiff.getShort(at)) {
                val entry = at + 2 + index * 12
                val tag = tiff.getShort(entry).toInt() and 0xFFFF
                assertTrue("tags are in order", tag > last)
                last = tag
                val count = tiff.getInt(entry + 4)
                val unit = when (tiff.getShort(entry + 2).toInt()) { 3 -> 2; 4 -> 4; 5 -> 8; else -> 1 }
                val place = if (count * unit <= 4) entry + 8 else tiff.getInt(entry + 8)
                when (tiff.getShort(entry + 2).toInt()) {
                    2 -> {
                        assertEquals(0, tiff.get(place + count - 1).toInt())
                        found[tag] = String(tiff.array(), place, count - 1, Charsets.UTF_8)
                    }
                    3 -> found[tag] = listOf(tiff.getShort(place).toInt())
                    4 -> directory(tiff.getInt(place))
                    5 -> found[tag] = (0 until count * 2).map { tiff.getInt(place + it * 4) }
                    else -> found[tag] = (0 until count).map { tiff.get(place + it).toInt() }
                }
            }
        }
        directory(tiff.getInt(4))
        return found
    }

    @Test
    fun writesPlaceAndCameraWithTheDateOfToday() {
        val photo = PhotoExif.adding(sydney, jpeg, now)
        val today = SimpleDateFormat("yyyy:MM:dd HH:mm:ss", Locale.US).format(now)
        val found = read(photo)
        assertEquals("Google", found[0x010F])
        assertEquals("Pixel 9", found[0x0110])
        assertEquals(listOf(1), found[0x0112])
        for (tag in listOf(0x0132, 0x9003, 0x9004)) assertEquals(today, found[tag])
        for (tag in 0x9010..0x9012) assertTrue(Regex("[+-]\\d\\d:\\d\\d").matches(found[tag] as String))
        assertEquals("S", found[1])
        assertEquals(listOf(33, 1, 51, 1, 244_800, 10_000), found[2])
        assertEquals("E", found[3])
        assertEquals(listOf(151, 1, 12, 1, 550_800, 10_000), found[4])
        assertEquals(listOf(1), found[5])
        assertEquals(listOf(450, 100), found[6])
        // The rest of the picture stays as it was.
        assertArrayEquals(jpeg.copyOfRange(2, jpeg.size), photo.copyOfRange(photo.size - jpeg.size + 2, photo.size))
        // Saving the photo finds these dates and can set them.
        val file = File.createTempFile("dates", ".jpg")
        try {
            file.writeBytes(photo)
            setPhotoDates(file.path, PhotoDates("2027:01:02 03:04:05", "+08:00"))
            assertEquals("2027:01:02 03:04:05", read(file.readBytes())[0x9003])
        } finally {
            file.delete()
        }
    }

    @Test
    fun leavesOutWhatIsUnknown() {
        assertSame(jpeg, PhotoExif.adding(SourceInfo(), jpeg, now))
        val camera = read(PhotoExif.adding(SourceInfo(model = "Pixel 9"), jpeg, now))
        assertEquals("Pixel 9", camera[0x0110])
        assertTrue((0..6).none { it in camera } && 0x010F !in camera)
        val place = read(PhotoExif.adding(SourceInfo(Place(1.0, 2.0)), jpeg, now))
        assertTrue(0x010F !in place && 0x0110 !in place && 5 !in place && 6 !in place)
        assertEquals("N", place[1])
    }

    @Test
    fun replacesOlderExif() {
        val twice = PhotoExif.adding(SourceInfo(model = "Pixel 9"), PhotoExif.adding(sydney, jpeg, now), now)
        assertArrayEquals(PhotoExif.adding(SourceInfo(model = "Pixel 9"), jpeg, now), twice)
    }

    @Test
    fun theMovingPhotoStaysRight() {
        val video = byteArrayOf(0, 0, 0, 16) + "ftypmp42".toByteArray() + ByteArray(200) { it.toByte() }
        val cover = PhotoExif.adding(sydney, jpeg, now)
        val photo = movingPhoto(cover, video, 1.5)
        assertEquals(sydney.make, read(photo)[0x010F])
        val text = String(photo, Charsets.ISO_8859_1)
        assertTrue(text.indexOf("Exif") < text.indexOf("http://ns.adobe.com/xap"))
        assertTrue("Item:Length=\"${video.size + 75}\"" in text && "Item:Padding=\"24\"" in text)
        // The trailer after the picture does not depend on the EXIF data.
        val plain = movingPhoto(jpeg, video, 1.5)
        val trailer = video.size + 24 + 75
        assertArrayEquals(plain.copyOfRange(plain.size - trailer, plain.size), photo.copyOfRange(photo.size - trailer, photo.size))
    }

    /** Set `LP_KEEP_EXIF` to a real JPEG to turn it into a moving photo that other programs can check. */
    @Test
    fun writesAFileForOtherPrograms() {
        val file = File(System.getenv("LP_KEEP_EXIF") ?: return)
        val video = byteArrayOf(0, 0, 0, 16) + "ftypmp42".toByteArray() + ByteArray(200)
        file.writeBytes(movingPhoto(PhotoExif.adding(sydney, file.readBytes(), now), video, 1.5))
    }
}
