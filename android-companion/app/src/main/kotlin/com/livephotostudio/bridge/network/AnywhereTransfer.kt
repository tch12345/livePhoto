package com.livephotostudio.bridge.network

import com.livephotostudio.core.P2pDevice
import com.livephotostudio.core.P2pEvent
import com.livephotostudio.core.P2pException
import com.livephotostudio.core.P2pInbox
import com.livephotostudio.core.P2pItem
import com.livephotostudio.core.P2pKind
import com.livephotostudio.core.P2pMe
import com.livephotostudio.core.P2pObserver
import com.livephotostudio.core.P2pSession
import com.livephotostudio.core.forgetP2pDevice
import com.livephotostudio.core.rememberedP2pDevices
import com.livephotostudio.core.setP2pAcceptsAll
import com.livephotostudio.core.startP2pInbox
import com.livephotostudio.core.startP2pReceive
import com.livephotostudio.core.startP2pSend
import java.io.File

/**
 * Transfers with devices on any network: one that was started here, and the inbox that remembered devices call. The work is done by the Rust core (`livephoto-p2p`).
 * [onEvent] is called on a thread of the core, and never for a transfer that was replaced or stopped.
 */
class AnywhereTransfer(
    private val me: P2pMe,
    private val onCall: (P2pEvent) -> Unit = {},
    private val onEvent: (P2pEvent) -> Unit,
) {
    private var inbox: P2pInbox? = null
    private var session: P2pSession? = null
    private var run = 0

    /** Also when it cannot start, there is one last event. [to] is the id of a remembered device; without it there is a new code. */
    fun send(items: List<P2pItem>, to: String? = null) = start { startP2pSend(items, me, to, it) }

    fun receive(code: String, folder: File) = start { startP2pReceive(code.trim(), folder.path, me, ACCEPTS, it) }

    /** Remembered devices can call from now on. Android stops the network of an app that is not on the screen. */
    @Synchronized
    fun openInbox(folder: File) {
        if (inbox != null) return
        val observer = object : P2pObserver {
            override fun onEvent(event: P2pEvent) = onCall(event)
        }
        // Without it nobody can call, and everything else still works.
        inbox = runCatching { startP2pInbox(folder.path, me, ACCEPTS, observer) }.getOrNull()
    }

    @Synchronized
    fun closeInbox() {
        inbox?.end()
        inbox?.close()
        inbox = null
    }

    @Synchronized
    fun answerCall(allow: Boolean, always: Boolean) {
        inbox?.answer(allow, always)
    }

    @Synchronized
    fun stopCall() {
        inbox?.stop()
    }

    @Synchronized
    fun answer(allow: Boolean, remember: Boolean) {
        session?.answer(allow, remember)
    }

    /** From Wi-Fi to 5G or back. Android does not tell the Rust core. */
    @Synchronized
    fun networkChanged() {
        session?.networkChanged()
        inbox?.networkChanged()
    }

    /** The remembered devices. */
    fun devices(): List<P2pDevice> = rememberedP2pDevices(me.devicesFile)

    /** Returns the devices that are left. */
    fun forget(id: String): List<P2pDevice> {
        runCatching { forgetP2pDevice(me.devicesFile, id) }
        return devices()
    }

    fun setAcceptsAll(id: String, acceptsAll: Boolean): List<P2pDevice> {
        runCatching { setP2pAcceptsAll(me.devicesFile, id, acceptsAll) }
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

    private companion object {
        /** Android has no use for the two files of a Live Photo, so the sender gives one JPEG with the video inside. */
        val ACCEPTS = listOf(P2pKind.MOTION_PHOTO, P2pKind.VIDEO)
    }
}
