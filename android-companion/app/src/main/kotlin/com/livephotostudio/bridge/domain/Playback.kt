package com.livephotostudio.bridge.domain

import com.livephotostudio.core.Playback
import kotlin.math.max
import kotlin.math.min

/** About which moment of the source is shown at a moment of the clip, while a finger moves or for a drawing. */
fun Playback.sourceMoment(time: Double, length: Double): Double = when (this) {
    Playback.FORWARD -> time
    Playback.REVERSE -> max(0.0, length - time)
    Playback.BOOMERANG -> min(time, max(0.0, length - time))
}

/** The places a small preview draws: no two closer than [shortestStep]. The last one is the main frame and always there. */
fun previewPlaces(times: List<Double>, shortestStep: Double): List<Int> {
    val places = ArrayList<Int>()
    for ((index, time) in times.withIndex()) {
        if (places.isEmpty() || index == times.lastIndex || time - times[places.last()] >= shortestStep) places += index
    }
    return places
}

/**
 * Hands out frames in any order, although a video can only be decoded forwards: a few frames at a time are read
 * into [pool], so a clip never has to fit into memory.
 *
 * @param order the frame shown at each place
 * @param load decodes frames, given in rising order without repeats, into as many pictures
 */
class FrameGroups<P : Any>(
    private val order: List<Int>,
    private val pool: List<P>,
    private val load: (List<Int>, List<P>) -> Unit,
) {
    private val ready = HashMap<Int, P>()

    val size: Int get() = order.size

    /** The picture at a place of the order. [kept] is still on screen, so nothing is read into it. */
    fun picture(place: Int, kept: P?): P {
        val frame = order[place]
        ready[frame]?.let { return it }
        val free = pool.filter { it !== kept }
        val wanted = order.subList(place, min(place + free.size, order.size)).distinct().sorted()
        ready.clear()
        load(wanted, free.take(wanted.size))
        wanted.zip(free).toMap(ready)
        return ready.getValue(frame)
    }

    companion object {
        private const val MOST = 9
        private const val FEWEST = 3
        private const val PIXELS = 24_000_000L

        /** How many pictures of a size to hold: about 130 MB with their smaller copies, but never fewer than three. */
        fun poolSize(width: Int, height: Int): Int =
            (PIXELS / max(1L, width.toLong() * height)).coerceIn(FEWEST.toLong(), MOST.toLong()).toInt()
    }
}
