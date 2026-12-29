package com.livephotostudio.bridge.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder

class AudioWaveformTest {
    @Test
    fun `buckets and normalizes stereo pcm peaks`() {
        val acc = PeakAccumulator(buckets = 16, durationUs = 1_000_000L)
        val buf = ByteBuffer.allocate(32 * 4).order(ByteOrder.LITTLE_ENDIAN)
        for (i in 0 until 32) {
            val amp: Short = if (i < 16) 8192 else -16384
            buf.putShort(amp)
            buf.putShort(0)
        }
        buf.flip()
        acc.addPcm16(buf, 0, buf.limit(), presentationTimeUs = 0L, sampleRate = 32, channelCount = 2)
        val peaks = acc.finish()
        assertEquals(16, peaks.size)
        assertTrue(peaks[0] in 0.49f..0.51f)
        assertTrue(peaks[15] in 0.99f..1.0f)
    }

    @Test
    fun `empty accumulator returns empty list`() {
        val acc = PeakAccumulator(buckets = 16, durationUs = 1_000_000L)
        assertTrue(acc.finish().isEmpty())
    }
}
