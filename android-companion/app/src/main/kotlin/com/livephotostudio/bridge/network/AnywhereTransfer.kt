package com.livephotostudio.bridge.network

import com.livephotostudio.core.P2pEvent
import com.livephotostudio.core.P2pException
import com.livephotostudio.core.P2pKind
import com.livephotostudio.core.P2pObserver
import com.livephotostudio.core.P2pOffer
import com.livephotostudio.core.P2pSession
import com.livephotostudio.core.startP2pReceive
import com.livephotostudio.core.startP2pSend
import java.io.File

/**
 * One transfer with a device on any network. The work is done by the Rust core (`livephoto-p2p`).
 * [onEvent] is called on a thread of the core, and never for a transfer that was replaced or stopped.
 */
class AnywhereTransfer(private val onEvent: (P2pEvent) -> Unit) {
    private var session: P2pSession? = null
    private var run = 0

    /** Also when it cannot start, there is one last event. */
    fun send(file: File, kind: P2pKind, title: String) =
        start { startP2pSend(listOf(P2pOffer(kind, listOf(file.path))), title, it) }

    /** Android has no use for the two files of a Live Photo, so the sender gives one JPEG with the video inside. */
    fun receive(code: String, folder: File, deviceName: String) = start {
        startP2pReceive(code.trim(), folder.path, deviceName, listOf(P2pKind.MOTION_PHOTO, P2pKind.VIDEO), it)
    }

    fun answer(allow: Boolean) {
        session?.answer(allow)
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
