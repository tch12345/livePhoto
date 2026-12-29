package com.livephotostudio.bridge.codec

import com.livephotostudio.bridge.domain.cleanName

/**
 * Finds the maker and model of the camera in an MP4 or MOV file, because Android has no key for them. They are in the
 * `mdta` metadata (Android and iPhone) or in the older `udta` texts. A damaged file only gives nothing.
 */
object CameraNames {
    private const val MAX_BOXES = 1000
    private const val MAX_KEYS_BYTES = 64 * 1024L
    private const val MAX_TEXT_BYTES = 1024L
    private val KEYS = listOf(
        "com.android.manufacturer" to "com.android.model",
        "com.apple.quicktime.make" to "com.apple.quicktime.model",
    )

    /** The bytes from [from] up to [to] belong to the box, without its head. */
    private class Box(val code: Long, val from: Long, val to: Long)

    /** Returns maker and model. [read] returns the bytes at a place, fewer at the end of the file. */
    fun find(length: Long, read: (Long, Int) -> ByteArray?): Pair<String?, String?> {
        val file = Reader(read)
        val moov = file.boxes(0, length).firstOrNull { it.code == code("moov") } ?: return null to null
        val inside = file.boxes(moov.from, moov.to)
        val user = inside.filter { it.code == code("udta") }.flatMap { file.boxes(it.from, it.to) }
        // Both names come from the same place, so they always belong together.
        return (inside + user).filter { it.code == code("meta") }.flatMap { file.keyed(it) }
            .plus(file.userText(user, "\u00A9mak") to file.userText(user, "\u00A9mod"))
            .firstOrNull { it.first != null || it.second != null } ?: (null to null)
    }

    private fun code(name: String) = number(name.toByteArray(Charsets.ISO_8859_1), 0, 4)

    private fun number(bytes: ByteArray, from: Int, count: Int) =
        (from until from + count).fold(0L) { all, index -> all shl 8 or (bytes[index].toLong() and 0xFF) }

    private class Reader(private val read: (Long, Int) -> ByteArray?) {

        fun boxes(from: Long, to: Long): List<Box> {
            val found = ArrayList<Box>()
            var at = from
            while (at + 8 <= to && found.size < MAX_BOXES) {
                val head = read(at, 16) ?: break
                if (head.size < 8) break
                val short = number(head, 0, 4)
                if (short == 1L && head.size < 16) break
                val headSize = if (short == 1L) 16 else 8
                val size = when (short) {
                    0L -> to - at
                    1L -> number(head, 8, 8)
                    else -> short
                }
                if (size < headSize || size > to - at) break
                found += Box(number(head, 4, 4), at + headSize, at + size)
                at += size
            }
            return found
        }

        private fun bytes(from: Long, to: Long, limit: Long): ByteArray? {
            if (to - from !in 0..limit) return null
            return read(from, (to - from).toInt())?.takeIf { it.size.toLong() == to - from }
        }

        /** The pairs of maker and model in a `meta` box: `keys` holds the names, `ilst` the values by number. */
        fun keyed(meta: Box): List<Pair<String?, String?>> {
            // MP4 puts 4 bytes before the first box, QuickTime does not.
            val head = read(meta.from, 8)?.takeIf { it.size == 8 } ?: return emptyList()
            val inside = boxes(if (number(head, 4, 4) == code("hdlr")) meta.from else meta.from + 4, meta.to)
            val keys = inside.firstOrNull { it.code == code("keys") }?.let { keyNumbers(it) } ?: return emptyList()
            val values = inside.firstOrNull { it.code == code("ilst") }?.let { boxes(it.from, it.to) } ?: return emptyList()
            fun value(key: String): String? {
                val number = keys[key] ?: return null
                val item = values.firstOrNull { it.code == number } ?: return null
                val data = boxes(item.from, item.to).firstOrNull { it.code == code("data") } ?: return null
                val bytes = bytes(data.from, data.to, MAX_TEXT_BYTES) ?: return null
                // 4 bytes for the type, where 1 is UTF-8, and 4 for the language
                if (bytes.size < 8 || number(bytes, 0, 4) != 1L) return null
                return cleanName(String(bytes, 8, bytes.size - 8, Charsets.UTF_8))
            }
            return KEYS.map { (make, model) -> value(make) to value(model) }
        }

        private fun keyNumbers(box: Box): Map<String, Long>? {
            val bytes = bytes(box.from, box.to, MAX_KEYS_BYTES) ?: return null
            val found = HashMap<String, Long>()
            var at = 8 // version and count
            var number = 1L
            while (at + 8 <= bytes.size) {
                val size = number(bytes, at, 4)
                if (size < 8 || size > bytes.size - at) break
                found[String(bytes, at + 8, size.toInt() - 8, Charsets.UTF_8)] = number++
                at += size.toInt()
            }
            return found
        }

        /** An older text: its length, its language, then the text. */
        fun userText(user: List<Box>, name: String): String? {
            val box = user.firstOrNull { it.code == code(name) } ?: return null
            val bytes = bytes(box.from, box.to, MAX_TEXT_BYTES) ?: return null
            if (bytes.size < 4) return null
            val size = number(bytes, 0, 2).toInt()
            return if (size > bytes.size - 4) null else cleanName(String(bytes, 4, size, Charsets.UTF_8))
        }
    }
}
