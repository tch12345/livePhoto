package com.livephotostudio.bridge.codec

import java.io.ByteArrayOutputStream
import java.io.File
import java.util.Random
import kotlin.math.abs
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class GifWriterTest {
    private class Picture(val pixels: IntArray, val delay: Int)

    /** Reads a GIF as its description says, independent of the writer. */
    private class Reader(private val data: ByteArray) {
        private var at = 0
        var width = 0
        var height = 0
        var repeats = -1
        val pictures = ArrayList<Picture>()

        private fun byte() = data[at++].toInt() and 0xFF
        private fun short() = byte() or (byte() shl 8)

        private fun blocks(): ByteArray {
            val all = ByteArrayOutputStream()
            while (true) {
                val size = byte()
                if (size == 0) return all.toByteArray()
                all.write(data, at, size)
                at += size
            }
        }

        fun read(): Reader {
            assertEquals("GIF89a", String(data, 0, 6))
            at = 6
            width = short()
            height = short()
            assertEquals("no shared colours", 0, byte() and 0x80)
            at += 2
            var delay = 0
            while (true) {
                when (val kind = byte()) {
                    0x21 -> when (byte()) {
                        0xF9 -> {
                            val block = blocks()
                            delay = (block[1].toInt() and 0xFF) or ((block[2].toInt() and 0xFF) shl 8)
                        }
                        0xFF -> {
                            val block = blocks()
                            assertEquals("NETSCAPE2.0", String(block, 0, 11))
                            repeats = block[12].toInt() or (block[13].toInt() shl 8)
                        }
                    }
                    0x2C -> {
                        assertEquals(listOf(0, 0, width, height), listOf(short(), short(), short(), short()))
                        val flags = byte()
                        assertEquals(0x80, flags and 0xC0)
                        val colours = IntArray(2 shl (flags and 7)) { (byte() shl 16) or (byte() shl 8) or byte() }
                        val first = byte()
                        pictures += Picture(IntArray(width * height).also { out ->
                            val indexes = unpack(blocks(), first)
                            assertEquals(out.size, indexes.size)
                            indexes.forEachIndexed { index, colour -> out[index] = colours[colour] }
                        }, delay)
                    }
                    0x3B -> {
                        assertEquals("nothing after the end", data.size, at)
                        return this
                    }
                    else -> throw AssertionError("Unknown block $kind")
                }
            }
        }

        private fun unpack(bytes: ByteArray, first: Int): List<Int> {
            val clear = 1 shl first
            val out = ArrayList<Int>()
            var table = ArrayList<IntArray>()
            var size = first + 1
            var bit = 0
            var before: IntArray? = null
            fun restart() {
                table = ArrayList((0 until clear + 2).map { intArrayOf(it) })
                size = first + 1
                before = null
            }
            restart()
            while (true) {
                var code = 0
                for (index in 0 until size) {
                    code = code or ((bytes[bit / 8].toInt() shr (bit % 8) and 1) shl index)
                    bit += 1
                }
                if (code == clear) {
                    restart()
                    continue
                }
                if (code == clear + 1) {
                    assertTrue("no data after the end", bytes.size * 8 - bit < 8)
                    return out
                }
                val last = before
                val run = when {
                    code < table.size -> table[code]
                    last != null && code == table.size -> last + last[0]
                    else -> throw AssertionError("Impossible code $code")
                }
                run.forEach { out += it }
                if (last != null && table.size < 4096) table.add(last + run[0])
                if (table.size == 1 shl size && size < 12) size += 1
                before = run
            }
        }
    }

    private fun gif(width: Int, height: Int, vararg pictures: Picture): ByteArray {
        val out = ByteArrayOutputStream()
        GifWriter(out, width, height).use { writer -> pictures.forEach { writer.add(it.pixels, it.delay) } }
        return out.toByteArray()
    }

    private fun rgb(red: Int, green: Int, blue: Int) = (red shl 16) or (green shl 8) or blue

    @Test
    fun fewColours_comeBackExactly() {
        val colours = intArrayOf(rgb(0, 0, 0), rgb(255, 255, 255), rgb(200, 30, 90), rgb(1, 77, 254))
        val random = Random(5)
        // Every length up to 700 reaches each change of the code size at another place of the picture.
        for (size in (1..700) + listOf(4000, 4096, 4097, 20_000)) {
            val pixels = IntArray(size) { colours[random.nextInt(4)] }
            val read = Reader(gif(size, 1, Picture(pixels, 7))).read()
            assertArrayEquals("$size", pixels, read.pictures.single().pixels)
        }
    }

    @Test
    fun noise_fillsAndEmptiesTheCodeTable() {
        val random = Random(9)
        // 256 greys in groups of 8 share 32 colours; with other channels all 256 places of the palette are used.
        val colours = IntArray(256) { rgb((it and 0xF) * 16 + 8, (it shr 4) * 16 + 8, 128) }
        for (extra in 0..40) {
            val pixels = IntArray(300 * 100 + extra * 100) { colours[random.nextInt(256)] }
            val read = Reader(gif(100, pixels.size / 100, Picture(pixels, 7))).read()
            assertArrayEquals(pixels, read.pictures.single().pixels)
        }
    }

    @Test
    fun severalPictures_keepTheirOwnColoursAndPauses() {
        val red = IntArray(600) { rgb(it % 200, 0, 0) }
        val blue = IntArray(600) { rgb(0, 0, 255 - it % 200) }
        val read = Reader(gif(30, 20, Picture(red, 7), Picture(blue, 300))).read()
        assertEquals(listOf(30, 20, 0), listOf(read.width, read.height, read.repeats))
        assertEquals(listOf(7, 300), read.pictures.map { it.delay })
        assertTrue(read.pictures[0].pixels.all { it and 0xFFFF == 0 })
        assertTrue(read.pictures[1].pixels.all { it shr 8 == 0 })
    }

    /** A colourful picture: every colour is close, and the average error small. */
    private fun scene(width: Int, height: Int) = IntArray(width * height) {
        val x = it % width * 255 / width
        val y = it / width * 255 / height
        rgb(x, y, (x + y) / 2)
    }

    @Test
    fun manyColours_stayClose() {
        val pixels = scene(320, 180)
        val read = Reader(gif(320, 180, Picture(pixels, 7))).read().pictures.single().pixels
        val errors = pixels.indices.flatMap { index -> listOf(16, 8, 0).map { abs((pixels[index] shr it and 0xFF) - (read[index] shr it and 0xFF)) } }
        assertTrue("average ${errors.average()}", errors.average() < 6)
        assertTrue("worst ${errors.max()}", errors.max() < 32)
    }

    /** Java's own reader, which the Android SDK does not show to the compiler. */
    @Test
    fun anotherReaderSeesTheSamePicture() {
        val pixels = scene(213, 160)
        val bytes = gif(213, 160, Picture(pixels, 7), Picture(pixels.reversedArray(), 7))
        System.getenv("LP_KEEP_GIF")?.let { File(it).writeBytes(bytes) }
        val file = File.createTempFile("moving", ".gif")
        try {
            file.writeBytes(bytes)
            val image = Class.forName("javax.imageio.ImageIO").getMethod("read", File::class.java).invoke(null, file)
            val get = Class.forName("java.awt.image.BufferedImage").getMethod("getRGB", Int::class.java, Int::class.java)
            val ours = Reader(bytes).read().pictures[0].pixels
            for (index in ours.indices) {
                assertEquals(ours[index], (get.invoke(image, index % 213, index / 213) as Int) and 0xFFFFFF)
            }
        } finally {
            file.delete()
        }
    }

    @Test
    fun timing_isFifteenPicturesASecondAndAddsUpToTheLength() {
        for (fps in listOf(24.0, 29.97, 30.0, 60.0)) {
            val times = generateSequence(0) { it + 1 }.map { it / fps }.takeWhile { it < 2.499 }.toList()
            val shown = GifTiming.places(times).map { times[it] }
            assertTrue("$fps: ${shown.size}", shown.size in 37..38)
            val delays = GifTiming.delays(shown, 2.5)
            assertEquals("$fps", 250.0, delays.sum().toDouble(), 5.0)
            assertTrue(delays.all { it >= 2 })
        }
        // A slower video keeps all its pictures.
        assertEquals(10, GifTiming.places((0 until 10).map { it / 10.0 }).size)
    }
}
