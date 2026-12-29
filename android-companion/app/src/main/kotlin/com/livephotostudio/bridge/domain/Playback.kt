package com.livephotostudio.bridge.domain

import kotlin.math.max
import kotlin.math.min

/**
 * In which direction a clip plays. The clip keeps its length and the time of its main frame, without its sound.
 * The same rules as `Playback` in crates/livephoto-core, tested with `spec/adjustments.json`.
 */
enum class Playback(val id: String) {
    FORWARD("forward"),
    REVERSE("reverse"),

    /** Forward through the first half of the clip, then the same way back. */
    BOUNCE("boomerang");

    /**
     * Which frame is shown when: pairs of (place in [times], time in the new clip). [times] are the moments at which the
     * frames of a clip of [length] seconds are shown, in order.
     */
    fun plan(times: List<Double>, length: Double): List<Pair<Int, Double>> = when (this) {
        FORWARD -> times.mapIndexed { index, time -> index to time }
        // A frame starts, counted from the end, when it used to make way for the next one.
        REVERSE -> times.indices.reversed().map { it to max(0.0, length - (times.getOrNull(it + 1) ?: length)) }
        // Turns on a real frame, which is shown only once, so the turn does not stutter.
        BOUNCE -> {
            val turn = times.indexOfLast { it <= length / 2 + 0.001 }
            (0..turn).map { it to times[it] } + (0 until turn).reversed().map { it to 2 * times[turn] - times[it] }
        }
    }

    /** About which moment of the source is shown at a moment of the clip, while a finger moves or for a drawing. */
    fun sourceMoment(time: Double, length: Double): Double = when (this) {
        FORWARD -> time
        REVERSE -> max(0.0, length - time)
        BOUNCE -> min(time, max(0.0, length - time))
    }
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
