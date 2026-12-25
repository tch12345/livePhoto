package com.livephotostudio.bridge.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TransferProtocolTest {

    @Test
    fun normalizeBaseUrl_handlesPcIphoneAndroidAndDeepLinkUrls() {
        assertEquals(
            "http://192.168.1.25:54321/abc123",
            TransferProtocol.normalizeBaseUrl("http://192.168.1.25:54321/abc123/"),
        )
        assertEquals(
            "http://192.168.1.25:54321/abc123",
            TransferProtocol.normalizeBaseUrl("http://192.168.1.25:54321/abc123/android.jpg"),
        )
        assertEquals(
            "http://172.20.10.1:8080/tok",
            TransferProtocol.normalizeBaseUrl("http://172.20.10.1:8080/tok/upload"),
        )
        assertEquals(
            "http://192.168.1.25:54321/abc123",
            TransferProtocol.normalizeBaseUrl(
                "livephotostudio://import?manifest=http%3A%2F%2F192.168.1.25%3A54321%2Fabc123%2Fmanifest.json",
            ),
        )
        assertNull(TransferProtocol.normalizeBaseUrl("not-a-url"))
        assertNull(TransferProtocol.normalizeBaseUrl("ftp://192.168.1.2/file"))
    }

    @Test
    fun percentEncodeDecode_roundTripsUtf8AndSpaces() {
        val original = "MVIMG_2026_测试 照片 (1).jpg"
        val encoded = TransferProtocol.percentEncode(original)
        assertEquals(original, TransferProtocol.percentDecode(encoded))
    }

    @Test
    fun sanitizeFilename_preventsPathTraversal() {
        assertEquals(
            "secret.jpg",
            TransferProtocol.sanitizeFilename("../../etc/secret.jpg", "fallback.jpg"),
        )
        assertEquals(
            "fallback.jpg",
            TransferProtocol.sanitizeFilename("...", "fallback.jpg"),
        )
    }

    @Test
    fun ensureMotionPhotoFilename_addsMvimgPrefixWhenVerified() {
        assertEquals(
            "MVIMG_sunset.jpg",
            TransferProtocol.ensureMotionPhotoFilename("sunset.jpg", isMotionPhoto = true, timestampSec = 100L),
        )
        assertEquals(
            "MVIMG_20261225.jpg",
            TransferProtocol.ensureMotionPhotoFilename("MVIMG_20261225.jpg", isMotionPhoto = true, timestampSec = 100L),
        )
        assertEquals(
            "still.jpg",
            TransferProtocol.ensureMotionPhotoFilename("still.jpg", isMotionPhoto = false, timestampSec = 100L),
        )
    }

    @Test
    fun parseContentDispositionFilename_extractsPlainAndUtf8() {
        assertEquals(
            "MVIMG_1234.jpg",
            TransferProtocol.parseContentDispositionFilename("attachment; filename=\"MVIMG_1234.jpg\""),
        )
        assertEquals(
            "测试动态.jpg",
            TransferProtocol.parseContentDispositionFilename(
                "attachment; filename*=UTF-8''%E6%B5%8B%E8%AF%95%E5%8A%A8%E6%80%81.jpg",
            ),
        )
    }

    @Test
    fun buildAndroidManifestJson_containsExpectedFields() {
        val json = TransferProtocol.buildAndroidManifestJson(
            baseUrl = "http://192.168.1.5:9000/tok1",
            filename = "MVIMG_clip.jpg",
            title = "clip",
        )
        assertTrue(json.contains("\"kind\":\"android_motion_photo\""))
        assertTrue(json.contains("\"filename\":\"MVIMG_clip.jpg\""))
        assertTrue(json.contains("\"download_url\":\"http://192.168.1.5:9000/tok1/android.jpg\""))
        assertTrue(json.contains("\"photo_url\":\"http://192.168.1.5:9000/tok1/android.jpg\""))
    }
}
