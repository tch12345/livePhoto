package com.livephotostudio.bridge.codec

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.nio.charset.StandardCharsets

class MotionPhotoCodecTest {

    private fun minimalJpeg(): ByteArray = byteArrayOf(
        0xFF.toByte(), 0xD8.toByte(),
        0xFF.toByte(), 0xE0.toByte(), 0x00, 0x06,
        'J'.code.toByte(), 'F'.code.toByte(), 'I'.code.toByte(), 'F'.code.toByte(),
        0xFF.toByte(), 0xDA.toByte(), 0x00, 0x02,
        0xFF.toByte(), 0xD9.toByte(),
    )

    private fun minimalMp4(brand: String = "isom"): ByteArray {
        val b = brand.toByteArray(StandardCharsets.US_ASCII)
        return byteArrayOf(
            0x00, 0x00, 0x00, 0x14,
            'f'.code.toByte(), 't'.code.toByte(), 'y'.code.toByte(), 'p'.code.toByte(),
            b[0], b[1], b[2], b[3],
            0x00, 0x00, 0x02, 0x00,
            b[0], b[1], b[2], b[3],
        )
    }

    @Test
    fun buildAndExtractRoundTrip_xmpV2AndV1() {
        val jpeg = minimalJpeg()
        val mp4 = minimalMp4("isom")

        val motion = MotionPhotoCodec.build(jpeg, mp4, keyframeOffsetSec = 1.875)
        val info = MotionPhotoCodec.verify(motion)

        assertEquals(mp4.size, info.videoSize)
        assertEquals(1_875_000L, info.presentationTimestampUs)
        // JPEG EOI must immediately precede Samsung MotionPhoto_Data tag header (24 bytes).
        assertEquals(0xFF.toByte(), motion[info.jpegSize - 2])
        assertEquals(0xD9.toByte(), motion[info.jpegSize - 1])
        assertArrayEquals(
            byteArrayOf(0x00, 0x00, 0x30, 0x0A),
            motion.copyOfRange(info.jpegSize, info.jpegSize + 4),
        )
        assertArrayEquals(
            mp4,
            motion.copyOfRange(info.jpegSize + 24, info.jpegSize + 24 + mp4.size),
        )
        assertEquals(
            "SEFT",
            String(motion, motion.size - 4, 4, StandardCharsets.US_ASCII),
        )

        val extracted = MotionPhotoCodec.extract(motion)
        assertArrayEquals(mp4, extracted.videoBytes)
        assertEquals(1_875_000L, extracted.presentationTimestampUs)
        assertEquals(0xFF.toByte(), extracted.jpegBytes[0])
        assertEquals(0xD8.toByte(), extracted.jpegBytes[1])
        assertEquals(0xFF.toByte(), extracted.jpegBytes[extracted.jpegBytes.size - 2])
        assertEquals(0xD9.toByte(), extracted.jpegBytes[extracted.jpegBytes.size - 1])
    }

    @Test
    fun extract_googlePixelXmpV2Only_withoutMicroVideoOffset() {
        val mp4 = minimalMp4("mp42")
        val xmpXml = "<x:xmpmeta><rdf:RDF><rdf:Description Camera:MotionPhoto=\"1\" " +
            "Camera:MotionPhotoPresentationTimestampUs=\"920000\">" +
            "<Container:Directory><rdf:Seq>" +
            "<rdf:li><Container:Item Item:Semantic=\"Primary\" Item:Mime=\"image/jpeg\"/></rdf:li>" +
            "<rdf:li><Container:Item Item:Length=\"${mp4.size}\" Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\"/></rdf:li>" +
            "</rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>"

        val xmpHeader = "http://ns.adobe.com/xap/1.0/\u0000".toByteArray(StandardCharsets.US_ASCII)
        val xmpXmlBytes = xmpXml.toByteArray(StandardCharsets.UTF_8)
        val segLen = xmpHeader.size + xmpXmlBytes.size + 2

        val out = ByteArrayOutputStream()
        out.write(byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE1.toByte()))
        out.write((segLen ushr 8) and 0xFF)
        out.write(segLen and 0xFF)
        out.write(xmpHeader)
        out.write(xmpXmlBytes)
        out.write(byteArrayOf(0xFF.toByte(), 0xDA.toByte(), 0x00, 0x02, 0xFF.toByte(), 0xD9.toByte()))
        out.write(mp4)

        val extracted = MotionPhotoCodec.extract(out.toByteArray())
        assertArrayEquals(mp4, extracted.videoBytes)
        assertEquals(920_000L, extracted.presentationTimestampUs)
        assertEquals(0xFF.toByte(), extracted.jpegBytes[extracted.jpegBytes.size - 2])
        assertEquals(0xD9.toByte(), extracted.jpegBytes[extracted.jpegBytes.size - 1])
    }

    @Test
    fun extract_samsungMotionPhotoDataTrailer() {
        val mp4 = minimalMp4("isom")
        val jpegPrefix = byteArrayOf(
            0xFF.toByte(), 0xD8.toByte(),
            0xFF.toByte(), 0xDA.toByte(), 0x00, 0x02,
            0xFF.toByte(), 0xD9.toByte(),
        )
        val out = ByteArrayOutputStream()
        out.write(jpegPrefix)
        out.write("MotionPhoto_Data".toByteArray(StandardCharsets.US_ASCII))
        out.write(mp4)

        val extracted = MotionPhotoCodec.extract(out.toByteArray())
        assertArrayEquals(mp4, extracted.videoBytes)
        assertArrayEquals(jpegPrefix, extracted.jpegBytes)
    }

    @Test
    fun extract_rejectsPlainJpegWithoutMotionVideo() {
        val plain = minimalJpeg()
        assertNull(MotionPhotoCodec.inspectOrNull(plain))
        try {
            MotionPhotoCodec.extract(plain)
            fail("Expected MissingXmp exception for plain JPEG")
        } catch (_: MotionPhotoException.MissingXmp) {
            // Expected
        }
    }

    @Test
    fun build_replacesPreexistingXmpWhilePreservingExif() {
        val oldXmp = "http://ns.adobe.com/xap/1.0/\u0000<x:xmpmeta>old</x:xmpmeta>"
            .toByteArray(StandardCharsets.US_ASCII)
        val oldLen = oldXmp.size + 2

        val jpeg = ByteArrayOutputStream()
        jpeg.write(
            byteArrayOf(
                0xFF.toByte(), 0xD8.toByte(),
                0xFF.toByte(), 0xE1.toByte(), 0x00, 0x06,
                'E'.code.toByte(), 'x'.code.toByte(), 'i'.code.toByte(), 'f'.code.toByte(),
            ),
        )
        jpeg.write(byteArrayOf(0xFF.toByte(), 0xE1.toByte()))
        jpeg.write((oldLen ushr 8) and 0xFF)
        jpeg.write(oldLen and 0xFF)
        jpeg.write(oldXmp)
        jpeg.write(byteArrayOf(0xFF.toByte(), 0xDA.toByte(), 0x00, 0x02, 0xFF.toByte(), 0xD9.toByte()))

        val mp4 = minimalMp4("isom")
        val motion = MotionPhotoCodec.build(jpeg.toByteArray(), mp4, keyframeOffsetSec = 1.25)
        val info = MotionPhotoCodec.verify(motion)

        assertEquals(1_250_000L, info.presentationTimestampUs)
        val asText = String(motion, StandardCharsets.ISO_8859_1)
        assertTrue("EXIF segment must be preserved", asText.contains("Exif"))
        assertFalse("Old XMP must be replaced", asText.contains("<x:xmpmeta>old</x:xmpmeta>"))
    }

    @Test
    fun buildAndVerify_rejectsInvalidJpegAndCorruptedPayload() {
        try {
            MotionPhotoCodec.build("PNG".toByteArray(), minimalMp4())
            fail("Expected NotAJpeg exception")
        } catch (_: MotionPhotoException.NotAJpeg) {
            // Expected
        }

        val badMp4 = "NOT_AN_MP4_BOX_DATA".toByteArray(StandardCharsets.US_ASCII)
        val built = MotionPhotoCodec.build(minimalJpeg(), badMp4, keyframeOffsetSec = 0.5)
        try {
            MotionPhotoCodec.verify(built)
            fail("Expected InvalidVideoPayload exception")
        } catch (_: MotionPhotoException.InvalidVideoPayload) {
            // Expected
        }
    }
}
