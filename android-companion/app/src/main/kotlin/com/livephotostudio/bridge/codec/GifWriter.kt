package com.livephotostudio.bridge.codec

import java.io.Closeable
import java.io.OutputStream
import kotlin.math.max
import kotlin.math.roundToInt

/** Writes a GIF that repeats for ever, one picture after the other, each with its own 256 colours. */
class GifWriter(private val out: OutputStream, private val width: Int, private val height: Int) : Closeable {
    init {
        require(width in 1..0xFFFF && height in 1..0xFFFF) { "A GIF cannot be $width x $height" }
        text("GIF89a")
        short(width)
        short(height)
        bytes(0x70, 0, 0) // no shared colours
        bytes(0x21, 0xFF, 11)
        text("NETSCAPE2.0")
        bytes(3, 1, 0, 0, 0)
    }

    /** [pixels] are 0xAARRGGBB, row by row. [delay] is in hundredths of a second. */
    fun add(pixels: IntArray, delay: Int) {
        require(pixels.size == width * height) { "Wrong picture size" }
        val colours = GifPalette.of(pixels)
        bytes(0x21, 0xF9, 4, 0)
        short(delay)
        bytes(0, 0)
        bytes(0x2C)
        short(0)
        short(0)
        short(width)
        short(height)
        bytes(0x87) // 256 own colours
        val table = ByteArray(256 * 3)
        colours.table.forEachIndexed { index, colour ->
            table[index * 3] = (colour shr 16).toByte()
            table[index * 3 + 1] = (colour shr 8).toByte()
            table[index * 3 + 2] = colour.toByte()
        }
        out.write(table)
        Lzw(out).write(pixels, colours)
    }

    /** Ends the file and closes the stream. */
    override fun close() {
        out.use { it.write(0x3B) }
    }

    private fun text(value: String) = out.write(value.toByteArray(Charsets.US_ASCII))
    private fun bytes(vararg values: Int) = values.forEach { out.write(it) }
    private fun short(value: Int) = bytes(value and 0xFF, value shr 8 and 0xFF)

    /** The compression of GIF: codes of 9 to 12 bits for runs of colours seen before. */
    private class Lzw(private val out: OutputStream) {
        private val block = ByteArray(255)
        private var filled = 0
        private var waiting = 0
        private var waitingBits = 0
        private var bits = FIRST_BITS
        private var next = END + 1

        // A table with open places: the run (code before, colour) and its code.
        private val runs = IntArray(PLACES)
        private val codes = IntArray(PLACES)

        fun write(pixels: IntArray, colours: GifPalette) {
            out.write(8)
            runs.fill(-1)
            put(CLEAR)
            var code = colours.indexOf(pixels[0])
            for (at in 1 until pixels.size) {
                val colour = colours.indexOf(pixels[at])
                val run = code shl 8 or colour
                var place = (run * 0x9E3779B1L.toInt()) ushr (32 - PLACE_BITS)
                while (runs[place] != run && runs[place] != -1) place = (place + 1) and (PLACES - 1)
                if (runs[place] == run) {
                    code = codes[place]
                    continue
                }
                put(code)
                if (next < 4096) {
                    // The reader knows this run one code later, so the longer codes begin only now.
                    if (next == 1 shl bits) bits += 1
                    runs[place] = run
                    codes[place] = next++
                } else {
                    put(CLEAR)
                    runs.fill(-1)
                    bits = FIRST_BITS
                    next = END + 1
                }
                code = colour
            }
            put(code)
            if (next < 4096 && next == 1 shl bits) bits += 1
            put(END)
            if (waitingBits > 0) byte(waiting)
            flush()
            out.write(0)
        }

        private fun put(code: Int) {
            waiting = waiting or (code shl waitingBits)
            waitingBits += bits
            while (waitingBits >= 8) {
                byte(waiting and 0xFF)
                waiting = waiting ushr 8
                waitingBits -= 8
            }
        }

        private fun byte(value: Int) {
            block[filled++] = value.toByte()
            if (filled == block.size) flush()
        }

        private fun flush() {
            if (filled == 0) return
            out.write(filled)
            out.write(block, 0, filled)
            filled = 0
        }

        private companion object {
            const val CLEAR = 256
            const val END = 257
            const val FIRST_BITS = 9
            const val PLACE_BITS = 13
            const val PLACES = 1 shl PLACE_BITS
        }
    }
}

/** Up to 256 colours for one picture. Similar colours, equal in their first 5 bits, share one. */
class GifPalette private constructor(val table: IntArray, private val places: ByteArray) {

    fun indexOf(pixel: Int): Int = places[bucket(pixel)].toInt() and 0xFF

    private class Box(val from: Int, val to: Int, val channel: Int, val weight: Long)

    companion object {
        private const val COLOURS = 256

        private fun bucket(pixel: Int) = (pixel shr 9 and 0x7C00) or (pixel shr 6 and 0x3E0) or (pixel shr 3 and 0x1F)

        /** Splits the colours of the picture again and again where they differ most, until there are 256 groups. */
        fun of(pixels: IntArray): GifPalette {
            val counts = IntArray(1 shl 15)
            val sums = Array(3) { LongArray(1 shl 15) }
            for (pixel in pixels) {
                val at = bucket(pixel)
                counts[at] += 1
                for (channel in 0..2) sums[channel][at] += (pixel shr (16 - channel * 8) and 0xFF).toLong()
            }
            val used = counts.indices.filter { counts[it] > 0 }.toTypedArray()
            fun part(bucket: Int, channel: Int) = bucket shr (10 - channel * 5) and 0x1F

            fun box(from: Int, to: Int): Box {
                var widest = 0
                var range = -1
                for (channel in 0..2) {
                    var low = 31
                    var high = 0
                    for (at in from until to) {
                        val value = part(used[at], channel)
                        if (value < low) low = value
                        if (value > high) high = value
                    }
                    if (high - low > range) {
                        range = high - low
                        widest = channel
                    }
                }
                val pixelsInside = (from until to).sumOf { counts[used[it]].toLong() }
                return Box(from, to, widest, if (to - from < 2) 0 else pixelsInside * range)
            }

            val boxes = arrayListOf(box(0, used.size))
            while (boxes.size < COLOURS) {
                val chosen = boxes.maxByOrNull { it.weight }!!
                if (chosen.weight == 0L) break
                used.sortWith(compareBy { part(it, chosen.channel) }, chosen.from, chosen.to)
                val half = (chosen.from until chosen.to).sumOf { counts[used[it]].toLong() } / 2
                var split = chosen.from
                var seen = 0L
                while (split < chosen.to - 1 && seen < max(1L, half)) seen += counts[used[split++]]
                boxes.remove(chosen)
                boxes += box(chosen.from, split)
                boxes += box(split, chosen.to)
            }

            val table = IntArray(COLOURS)
            val places = ByteArray(1 shl 15)
            boxes.forEachIndexed { index, box ->
                val total = (box.from until box.to).sumOf { counts[used[it]].toLong() }
                for (channel in 0..2) {
                    val sum = (box.from until box.to).sumOf { sums[channel][used[it]] }
                    table[index] = table[index] or ((sum.toDouble() / total).roundToInt() shl (16 - channel * 8))
                }
                for (at in box.from until box.to) places[used[at]] = index.toByte()
            }
            return GifPalette(table, places)
        }
    }
}

/** Which frames a GIF shows, and for how long. */
object GifTiming {
    const val FPS = 15.0
    const val LONGEST_SIDE = 640

    /** The places of the frames, at most [FPS] a second. [times] are in seconds. */
    fun places(times: List<Double>): List<Int> {
        var next = 0.0
        return times.indices.filter { index ->
            val isShown = times[index] >= next - 0.002
            if (isShown) while (next <= times[index] + 0.002) next += 1 / FPS
            isShown
        }
    }

    /** Hundredths of a second for each picture. Rounded as moments, not as lengths, so the errors do not add up. */
    fun delays(shown: List<Double>, length: Double): List<Int> = shown.mapIndexed { index, time ->
        val end = shown.getOrNull(index + 1) ?: max(length, time + 1 / FPS)
        max(2, (end * 100).roundToInt() - (time * 100).roundToInt())
    }
}
