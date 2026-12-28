package com.livephotostudio.bridge.network

import com.livephotostudio.bridge.codec.MotionPhotoCodec
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.Socket
import java.net.URL
import java.nio.charset.StandardCharsets
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

class LocalHttpServerTest {

    @get:Rule
    val tempFolder = TemporaryFolder()

    private fun sampleMotionPhotoBytes(): ByteArray {
        val jpeg = byteArrayOf(
            0xFF.toByte(), 0xD8.toByte(),
            0xFF.toByte(), 0xDA.toByte(), 0x00, 0x02,
            0xFF.toByte(), 0xD9.toByte(),
        )
        val mp4 = byteArrayOf(
            0x00, 0x00, 0x00, 0x14,
            'f'.code.toByte(), 't'.code.toByte(), 'y'.code.toByte(), 'p'.code.toByte(),
            'i'.code.toByte(), 's'.code.toByte(), 'o'.code.toByte(), 'm'.code.toByte(),
            0x00, 0x00, 0x02, 0x00,
            'i'.code.toByte(), 's'.code.toByte(), 'o'.code.toByte(), 'm'.code.toByte(),
        )
        return MotionPhotoCodec.build(jpeg, mp4, keyframeOffsetSec = 1.0)
    }

    @Test
    fun serveMode_deliversAndroidJpgAndManifestToTransferClient() = runBlocking {
        val motionBytes = sampleMotionPhotoBytes()
        val hostedFile = File(tempFolder.root, "MVIMG_demo.jpg").apply { writeBytes(motionBytes) }
        val downloads = AtomicInteger(0)

        val server = LocalHttpServer(
            mode = LocalHttpServer.Mode.ServeMotionPhoto(
                file = hostedFile,
                filename = "MVIMG_demo.jpg",
                title = "Demo",
            ),
            cacheDir = tempFolder.newFolder("cache"),
            onDownload = { downloads.incrementAndGet() },
        )

        val port = server.start()
        try {
            val baseUrl = "http://127.0.0.1:$port/${server.token}/"

            // Verify manifest.json
            val manifestConn = URL("${baseUrl}manifest.json").openConnection() as HttpURLConnection
            assertEquals(200, manifestConn.responseCode)
            val manifestBody = manifestConn.inputStream.bufferedReader(StandardCharsets.UTF_8).use { it.readText() }
            assertTrue(manifestBody.contains("\"kind\":\"android_motion_photo\""))
            assertTrue(manifestBody.contains("MVIMG_demo.jpg"))

            // Download via TransferClient
            val client = TransferClient()
            val dl = client.downloadMotionPhoto(baseUrl, tempFolder.newFolder("dl"))
            try {
                assertEquals("MVIMG_demo.jpg", dl.suggestedFilename)
                assertArrayEquals(motionBytes, dl.tempFile.readBytes())
                assertEquals(1, downloads.get())
            } finally {
                dl.tempFile.delete()
            }
        } finally {
            server.stop()
        }
    }

    @Test
    fun receiveMode_acceptsUploadAndDoneFromTransferClient() = runBlocking {
        val motionBytes = sampleMotionPhotoBytes()
        val sourceFile = File(tempFolder.root, "MVIMG_send.jpg").apply { writeBytes(motionBytes) }
        val receivedName = AtomicReference<String>()
        val receivedBytes = AtomicReference<ByteArray>()

        val server = LocalHttpServer(
            mode = LocalHttpServer.Mode.ReceiveMotionPhoto,
            cacheDir = tempFolder.newFolder("rx-cache"),
            onUploadReceived = { tempFile, filename ->
                receivedName.set(filename)
                receivedBytes.set(tempFile.readBytes())
                true to "Saved"
            },
        )

        val port = server.start()
        try {
            val baseUrl = "http://127.0.0.1:$port/${server.token}/"
            val client = TransferClient()
            client.uploadFile(baseUrl, sourceFile, "MVIMG_测试.jpg")

            assertEquals("MVIMG_测试.jpg", receivedName.get())
            assertArrayEquals(motionBytes, receivedBytes.get())
        } finally {
            server.stop()
        }
    }

    @Test
    fun sharingEndsByItselfAfterTheTimeLimit() {
        val expired = CountDownLatch(1)
        val server = LocalHttpServer(
            mode = LocalHttpServer.Mode.ReceiveMotionPhoto,
            cacheDir = tempFolder.newFolder("limit"),
            timeLimitMs = 700,
            onExpired = { expired.countDown() },
        )
        val port = server.start()
        Socket("127.0.0.1", port).close()
        assertTrue("never expired", expired.await(5, TimeUnit.SECONDS))
        assertThrows(IOException::class.java) { Socket("127.0.0.1", port).close() }
        server.stop()
    }
}
