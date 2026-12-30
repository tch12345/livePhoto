package com.livephotostudio.bridge.domain

import com.livephotostudio.core.Verdict
import kotlinx.coroutines.CancellationException

enum class BatchItemState { WAITING, WORKING, DONE, FAILED }

/** One video of a batch. [photo] is the finished photo until it is saved. */
data class BatchItem<P>(
    val id: Int,
    val uriString: String,
    val name: String,
    val state: BatchItemState = BatchItemState.WAITING,
    val error: String? = null,
    val photo: P? = null,
    /** Whether it would move on the iPhone Lock Screen, once it is finished. */
    val verdict: Verdict = Verdict.PASS,
    val isSaved: Boolean = false,
)

data class BatchOptions(val removeSound: Boolean = false, val keepInfo: Boolean = true)

/**
 * Several videos, one after the other. The same behaviour as `ui/batch.js`. Everything here belongs to one thread;
 * [convert] moves the work to another one.
 */
class BatchQueue<P : Any>(
    private val convert: suspend (BatchItem<P>, BatchOptions) -> P,
    private val judge: (P) -> Verdict,
    private val describeError: (Exception) -> String,
    /** Removes the temporary file of a photo that is not needed any more. */
    private val discard: (P) -> Unit,
    private val onChange: () -> Unit,
) {
    var items: List<BatchItem<P>> = emptyList()
        private set
    var isRunning = false
        private set
    var isStopping = false
        private set
    private var nextId = 1

    fun count(state: BatchItemState): Int = items.count { it.state == state }

    /** Adds videos (address and name) that are not in the list yet, and returns them. */
    fun add(videos: List<Pair<String, String>>): List<BatchItem<P>> {
        val known = items.map { it.uriString }.toSet()
        val added = videos.distinctBy { it.first }.filter { it.first !in known }
            .map { (uriString, name) -> BatchItem<P>(nextId++, uriString, name) }
        items = items + added
        onChange()
        return added
    }

    /** One at a time: the encoder is busy with a single video already. A failed video never stops the others. */
    suspend fun run(options: BatchOptions) {
        if (isRunning) return
        isRunning = true
        isStopping = false
        onChange()
        try {
            while (!isStopping) {
                val item = items.firstOrNull { it.state == BatchItemState.WAITING } ?: break
                change(item.id) { it.copy(state = BatchItemState.WORKING, error = null) }
                try {
                    val photo = convert(item, options)
                    change(item.id) { it.copy(state = BatchItemState.DONE, photo = photo, verdict = judge(photo)) }
                } catch (e: CancellationException) {
                    change(item.id) { it.copy(state = BatchItemState.WAITING) }
                    throw e
                } catch (e: Exception) {
                    change(item.id) { it.copy(state = BatchItemState.FAILED, error = describeError(e)) }
                }
            }
        } finally {
            isRunning = false
            isStopping = false
            onChange()
        }
    }

    /** The video being converted is finished first. */
    fun stop() {
        isStopping = isRunning
        onChange()
    }

    fun retry(id: Int) = change(id) {
        if (it.state == BatchItemState.FAILED) it.copy(state = BatchItemState.WAITING, error = null) else it
    }

    fun remove(id: Int) = keep { it.id != id }

    fun clear() = keep { false }

    /**
     * Saves the finished photos one by one. Stops at the first problem, because the others would fail the same way.
     * Returns how many were saved, and the problem.
     */
    suspend fun saveAll(save: suspend (P) -> Unit): Pair<Int, Exception?> {
        var saved = 0
        for (id in items.map { it.id }) {
            val photo = items.firstOrNull { it.id == id }?.photo ?: continue
            try {
                save(photo)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                return saved to e
            }
            change(id) { it.copy(photo = null, isSaved = true) }
            discard(photo)
            saved += 1
        }
        return saved to null
    }

    private fun keep(wanted: (BatchItem<P>) -> Boolean) {
        val (left, gone) = items.partition { it.state == BatchItemState.WORKING || wanted(it) }
        items = left
        gone.forEach { it.photo?.let(discard) }
        onChange()
    }

    private fun change(id: Int, values: (BatchItem<P>) -> BatchItem<P>) {
        items = items.map { if (it.id == id) values(it) else it }
        onChange()
    }
}
