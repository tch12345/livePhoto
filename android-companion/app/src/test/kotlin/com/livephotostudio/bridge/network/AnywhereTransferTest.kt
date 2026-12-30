package com.livephotostudio.bridge.network

import com.livephotostudio.core.P2pEvent
import com.livephotostudio.core.P2pItem
import com.livephotostudio.core.P2pKind
import com.livephotostudio.core.P2pMe
import com.livephotostudio.core.P2pOffer
import com.livephotostudio.core.isP2pCode
import java.io.File
import java.nio.file.Files
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** What happens before anything goes over the network. Whole transfers are tested in `crates/livephoto-p2p`. */
class AnywhereTransferTest {
    private val events = CopyOnWriteArrayList<P2pEvent>()
    private val folder = Files.createTempDirectory("anywhere").toFile()
    private val transfer = AnywhereTransfer(P2pMe("Phone", File(folder, "devices.json").path)) { events += it }

    private fun video(file: File) = listOf(P2pItem(file.nameWithoutExtension, listOf(P2pOffer(P2pKind.VIDEO, listOf(file.path)))))

    @Test
    fun `other codes and wrong files end with one clear reason`() {
        assertFalse(isP2pCode("http://192.168.1.2:5000/abc/"))
        transfer.receive("http://192.168.1.2:5000/abc/", folder)
        transfer.send(video(File(folder, "missing.mp4")))
        transfer.send(video(File(folder, "notes.txt").apply { writeText("text") }))
        assertEquals(listOf("invalid_code", "unreadable", "unsupported"), events.map { (it as P2pEvent.Failed).code })
        assertEquals(emptyList<Any>(), transfer.devices())
        folder.deleteRecursively()
    }
}
