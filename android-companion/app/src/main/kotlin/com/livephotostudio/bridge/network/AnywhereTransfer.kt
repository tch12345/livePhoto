package com.livephotostudio.bridge.network

import com.livephotostudio.core.P2pDevice
import com.livephotostudio.core.P2pEvent
import com.livephotostudio.core.P2pException
import com.livephotostudio.core.P2pKind
import com.livephotostudio.core.P2pMe
import com.livephotostudio.core.P2pObserver
import com.livephotostudio.core.P2pOffer
import com.livephotostudio.core.P2pSession
import com.livephotostudio.core.P2pSource
import com.livephotostudio.core.forgetP2pDevice
import com.livephotostudio.core.rememberedP2pDevices
import com.livephotostudio.core.startP2pReceive
import com.livephotostudio.core.startP2pSend
import java.io.File

/**
 * One transfer with a device on any network. The work is done by the Rust core (`livephoto-p2p`).
 * [onEvent] is called on a thread of the core, and never for a transfer that was replaced or stopped.
 */
class AnywhereTransfer(private val me: P2pMe, private val onEvent: (P2pEvent) -> Unit) {
    private var session: P2pSession? = null
    private var run = 0

    /** Also when it cannot start, there is one last event. [to] is the id of a remembered device; without it there is a new code. */
    fun send(file: File, kind: P2pKind, title: String, to: String? = null) =
        start { startP2pSend(listOf(P2pOffer(kind, listOf(file.path))), title, me, to, it) }

    /** Android has no use for the two files of a Live Photo, so the sender gives one JPEG with the video inside. */
    fun receive(code: String, folder: File) = receive(P2pSource.Code(code.trim()), folder)

    fun receiveFrom(id: String, folder: File) = receive(P2pSource.Device(id), folder)

    private fun receive(from: P2pSource, folder: File) = start {
        startP2pReceive(from, folder.path, me, listOf(P2pKind.MOTION_PHOTO, P2pKind.VIDEO), it)
    }

    @Synchronized
    fun answer(allow: Boolean, remember: Boolean) {
        session?.answer(allow, remember)
    }

    /** From Wi-Fi to 5G or back. Android does not tell the Rust core. */
    @Synchronized
    fun networkChanged() {
        session?.networkChanged()
    }

    /** The devices that may receive without comparing the digits. */
    fun devices(): List<P2pDevice> = rememberedP2pDevices(me.devicesFile)

    /** Returns the devices that are left. */
    fun forget(id: String): List<P2pDevice> {
        runCatching { forgetP2pDevice(me.devicesFile, id) }
        return devices()
    }

    @Synchronized
    fun stop() {
        run += 1
        session?.stop()
        session?.close()
        session = null
    }

    @Synchronized
    private fun isCurrent(transfer: Int) = transfer == run

    @Synchronized
    private fun start(begin: (P2pObserver) -> P2pSession) {
        stop()
        val mine = run
        val observer = object : P2pObserver {
            override fun onEvent(event: P2pEvent) {
                if (isCurrent(mine)) this@AnywhereTransfer.onEvent(event)
            }
        }
        try {
            session = begin(observer)
        } catch (e: P2pException.CannotStart) {
            onEvent(P2pEvent.Failed(e.code))
        }
    }
}
