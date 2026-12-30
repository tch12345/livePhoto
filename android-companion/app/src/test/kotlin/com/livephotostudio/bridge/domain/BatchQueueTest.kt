package com.livephotostudio.bridge.domain

import com.livephotostudio.core.Verdict
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The same expectations as `tests/batch.test.mjs`, and what Android needs for its temporary files. */
class BatchQueueTest {
    private val converted = ArrayList<Pair<String, BatchOptions>>()
    private val discarded = ArrayList<String>()
    private var onConvert: suspend () -> Unit = {}

    private val queue: BatchQueue<String> = BatchQueue(
        convert = { item, options ->
            converted += item.uriString to options
            onConvert()
            if ("broken" in item.uriString) throw IllegalStateException("unreadable")
            "photo of ${item.uriString}"
        },
        judge = { Verdict.RISK },
        describeError = { it.message!! },
        discard = { discarded += it },
        onChange = {},
    )

    private fun add(vararg names: String) = queue.add(names.map { it to "$it.mp4" })
    private val states get() = queue.items.map { it.state }

    @Test
    fun aBrokenVideoDoesNotStopTheOthersAndCanBeTriedAgain() = runBlocking {
        add("a", "broken", "c", "a")
        assertEquals(1, add("c", "d").size)
        queue.remove(queue.items.last().id)
        assertEquals(3, queue.items.size)
        val silent = BatchOptions(removeSound = true, keepInfo = false)
        queue.run(silent)
        assertEquals(listOf(BatchItemState.DONE, BatchItemState.FAILED, BatchItemState.DONE), states)
        assertEquals("unreadable", queue.items[1].error)
        assertEquals(Verdict.RISK, queue.items[0].verdict)
        assertTrue(converted.all { it.second == silent })
        queue.retry(queue.items[0].id) // only a failed one can be tried again
        queue.retry(queue.items[1].id)
        assertEquals(1, queue.count(BatchItemState.WAITING))
        assertNull(queue.items[1].error)
        queue.run(BatchOptions())
        assertEquals(4, converted.size)
        queue.clear()
        assertTrue(queue.items.isEmpty())
    }

    @Test
    fun stopsAfterTheVideoItIsWorkingOn() = runBlocking {
        onConvert = { queue.stop() }
        add("a", "b")
        queue.run(BatchOptions())
        assertEquals(listOf(BatchItemState.DONE, BatchItemState.WAITING), states)
        assertFalse(queue.isRunning || queue.isStopping)
        queue.stop() // without a run it does nothing
        onConvert = {}
        queue.run(BatchOptions())
        assertEquals(listOf(BatchItemState.DONE, BatchItemState.DONE), states)
    }

    @Test
    fun theVideoBeingConvertedStaysAndNewOnesJoin() = runBlocking {
        val gate = CompletableDeferred<Unit>()
        onConvert = { gate.await() }
        add("a", "b")
        val job = launch { queue.run(BatchOptions()) }
        yield()
        assertEquals(listOf(BatchItemState.WORKING, BatchItemState.WAITING), states)
        queue.run(BatchOptions()) // a second run does not start
        queue.clear()
        assertEquals(listOf("a"), queue.items.map { it.uriString })
        add("c")
        gate.complete(Unit)
        job.join()
        assertEquals(listOf("a", "c"), converted.map { it.first })
        assertEquals(listOf(BatchItemState.DONE, BatchItemState.DONE), states)
    }

    @Test
    fun aCancelledRunLeavesTheVideoWaiting() = runBlocking {
        onConvert = { CompletableDeferred<Unit>().await() }
        add("a")
        val job = launch { queue.run(BatchOptions()) }
        yield()
        job.cancelAndJoin()
        assertEquals(listOf(BatchItemState.WAITING), states)
        assertFalse(queue.isRunning)
    }

    @Test
    fun filesAreDeletedOnceTheyAreSavedOrRemoved() = runBlocking {
        add("a", "b", "c")
        queue.run(BatchOptions())
        queue.remove(queue.items[0].id)
        assertEquals(listOf("photo of a"), discarded)
        assertEquals(2 to null, queue.saveAll {})
        assertEquals(listOf("photo of a", "photo of b", "photo of c"), discarded)
        assertTrue(queue.items.all { it.isSaved && it.photo == null && it.state == BatchItemState.DONE })
        assertEquals(0 to null, queue.saveAll {})
        queue.clear()
        assertEquals(3, discarded.size)
    }

    @Test
    fun savingStopsAtTheFirstProblemAndKeepsTheRest() = runBlocking {
        add("a", "b", "c")
        queue.run(BatchOptions())
        val problem = IllegalStateException("full")
        assertEquals(1 to problem, queue.saveAll { if ("b" in it.removePrefix("photo of ")) throw problem })
        assertEquals(listOf(true, false, false), queue.items.map { it.isSaved })
        assertEquals(listOf("photo of a"), discarded)
        try {
            queue.saveAll { throw CancellationException() }
            throw AssertionError("cancelling is not a problem to report")
        } catch (_: CancellationException) {
        }
        assertEquals(2, queue.items.count { it.photo != null })
    }
}
