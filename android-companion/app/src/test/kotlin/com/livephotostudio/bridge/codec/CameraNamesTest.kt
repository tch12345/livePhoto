package com.livephotostudio.bridge.codec

import org.junit.Assert.assertEquals
import org.junit.Test
import java.nio.ByteBuffer

class CameraNamesTest {
    private val unknown: Pair<String?, String?> = null to null

    private fun int(value: Int) = ByteBuffer.allocate(4).putInt(value).array()
    private fun raw(name: String) = name.toByteArray(Charsets.ISO_8859_1)
    private fun box(name: ByteArray, vararg parts: ByteArray): ByteArray {
        val body = parts.fold(ByteArray(0)) { all, part -> all + part }
        return int(body.size + 8) + name + body
    }
    private fun box(name: String, vararg parts: ByteArray) = box(raw(name), *parts)

    /** [head] is empty in QuickTime and 4 bytes in MP4. */
    private fun meta(values: List<Pair<String, String>>, head: ByteArray = ByteArray(0), kind: Int = 1) = box(
        "meta", head,
        box("hdlr", ByteArray(24)),
        box("keys", int(0), int(values.size), *values.map { box("mdta", raw(it.first)) }.toTypedArray()),
        box("ilst", *values.mapIndexed { i, it -> box(int(i + 1), box("data", int(kind), int(0), it.second.toByteArray())) }.toTypedArray()),
    )

    private fun movie(vararg inside: ByteArray) = box("ftyp", raw("mp42"), int(0)) + box("mdat", ByteArray(100)) +
        box("moov", box("mvhd", ByteArray(100)), *inside)

    private fun find(file: ByteArray) = CameraNames.find(file.size.toLong()) { at, count ->
        if (at >= file.size) null else file.copyOfRange(at.toInt(), minOf(file.size.toLong(), at + count).toInt())
    }

    private val pixel = listOf("com.android.version" to "16", "com.android.manufacturer" to "Google", "com.android.model" to "Pixel 9")

    @Test
    fun readsAndroidAndIphoneVideos() {
        assertEquals("Google" to "Pixel 9", find(movie(meta(pixel))))
        assertEquals("Google" to "Pixel 9", find(movie(box("udta", meta(pixel, head = int(0))))))
        val iphone = listOf("com.apple.quicktime.make" to "Apple", "com.apple.quicktime.model" to "iPhone 17 Pro")
        assertEquals("Apple" to "iPhone 17 Pro", find(movie(meta(iphone))))
    }

    @Test
    fun readsOlderTexts() {
        fun text(name: String, value: String, size: Int = value.length) =
            box(name, byteArrayOf(0, size.toByte(), 0x15, 0xC7.toByte()), raw(value))
        assertEquals("Canon" to "EOS R5", find(movie(box("udta", text("\u00A9mak", "Canon"), text("\u00A9mod", "EOS R5"), int(0)))))
        assertEquals(unknown, find(movie(box("udta", text("\u00A9mak", "Canon", size = 200)))))
    }

    @Test
    fun findsBoxesBehindALargeOne() {
        val large = int(1) + raw("mdat") + ByteBuffer.allocate(8).putLong(116).array() + ByteArray(100)
        assertEquals("Google" to "Pixel 9", find(large + movie(meta(pixel))))
    }

    @Test
    fun namesThatAreMissingEmptyOrNoTextAreUnknown() {
        assertEquals(unknown, find(movie()))
        assertEquals(unknown, find(movie(meta(listOf("com.android.version" to "16")))))
        assertEquals(unknown, find(movie(meta(listOf("com.android.model" to "  ")))))
        assertEquals(unknown, find(movie(meta(pixel, kind = 13))))
        assertEquals(unknown, find(ByteArray(0)))
    }

    @Test
    fun aDamagedFileNeverFails() {
        val whole = movie(box("udta", box("\u00A9mak", byteArrayOf(0, 1, 0, 0, 65))), meta(pixel, head = int(0)))
        for (length in whole.indices) find(whole.copyOf(length))
        for (at in whole.indices) for (value in listOf(0, 1, 0x7F, 0xFF)) find(whole.copyOf().also { it[at] = value.toByte() })
    }
}
