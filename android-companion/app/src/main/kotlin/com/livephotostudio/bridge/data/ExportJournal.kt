package com.livephotostudio.bridge.data

import java.io.File
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Remembers a running export in a small file. Android can close the app without a word, and then this is all that tells
 * the user, at the next start, that the Motion Photo was not finished.
 */
class ExportJournal(private val folder: File, private val usedMb: () -> Int = ::processMb) {
    /** [percent] of the work, and the most memory the app used until then. */
    data class Note(val percent: Int, val peakMb: Int)

    private val file = File(folder, "export-note.txt")
    private val percent = AtomicReference(0)

    /** Runs [work] and keeps the note up to date. An error or a cancelled export is not an interruption. */
    suspend fun <T> during(scope: CoroutineScope, work: suspend () -> T): T {
        percent.set(0)
        var peak = usedMb()
        write(peak)
        val writer = scope.launch {
            while (isActive) {
                delay(500)
                peak = maxOf(peak, usedMb())
                write(peak)
            }
        }
        try {
            return work()
        } finally {
            writer.cancel()
            synchronized(this) {
                percent.set(null)
                file.delete()
            }
        }
    }

    fun reached(share: Float) {
        percent.updateAndGet { before -> before?.let { (share * 100).toInt() } }
    }

    /** The note of an export that never ended, and removes the unfinished files. Only at the start of the app. */
    fun collectAfterLaunch(): Note? {
        val numbers = runCatching { file.readText().split(' ').map { it.toInt() } }.getOrNull()
        file.delete()
        File(folder, "studio-staging").deleteRecursively()
        folder.listFiles { found -> LEFTOVERS.any { found.name.startsWith(it) } }?.forEach { it.delete() }
        return numbers?.takeIf { it.size == 2 }?.let { (percent, peakMb) -> Note(percent, peakMb) }
    }

    private fun write(peakMb: Int) = synchronized(this) {
        percent.get()?.let { runCatching { file.writeText("$it $peakMb") } }
        Unit
    }

    private companion object {
        val LEFTOVERS = listOf("studio-motion-", "check-")
    }
}

/** The memory of the whole app, decoders and pictures included, from `/proc`. */
private fun processMb(): Int = runCatching {
    File("/proc/self/status").useLines { lines ->
        lines.first { it.startsWith("VmRSS:") }.filter { it.isDigit() }.toInt() / 1000
    }
}.getOrDefault(0)
