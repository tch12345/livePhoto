package com.livephotostudio.bridge.domain

import com.livephotostudio.core.readDivider
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/** The Rust core answers in the Android app as in every other one: `spec/decode-policy.json`. */
class ReadSizeTest {
    private val spec = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "spec/decode-policy.json") }.first { it.isFile }.readText()

    @Test
    fun readsVideosAsLargeAsTheSharedExamples() {
        val example = Regex(
            """"name": "([^"]+)", "video": \[(\d+), (\d+)], "panel": \[(\d+), (\d+)], "zoom": ([\d.]+), "divider": (\d)""",
        )
        val examples = example.findAll(spec).map { it.groupValues }.toList()
        assertEquals(Regex("\"name\"").findAll(spec).count(), examples.size)
        for (it in examples) {
            val divider = readDivider(it[2].toDouble(), it[3].toDouble(), it[4].toDouble(), it[5].toDouble(), it[6].toDouble())
            assertEquals(it[1], it[7].toInt(), divider)
        }
    }
}
