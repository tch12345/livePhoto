package com.livephotostudio.bridge.media

import android.content.Context
import android.media.Image
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import android.os.SystemClock
import com.livephotostudio.bridge.domain.BrightnessGrid
import com.livephotostudio.bridge.domain.FrameChange
import com.livephotostudio.bridge.domain.FrameMotion
import java.io.IOException
import kotlin.math.abs
import kotlin.math.max

/** Measures how much every frame of a clip differs from the one before it. */
internal object MotionMeter {
    /** [times] are seconds from the start of the clip, as in [EditRenderer]. */
    class Reading(val motion: FrameMotion, times: List<Double>) {
        val repeatedTimes: List<Double> = motion.repeated.map { times[it] }
    }

    /** Blocks. [checkpoint] throws when the work was cancelled. */
    fun measure(context: Context, uri: Uri, startUs: Long, endUs: Long, checkpoint: () -> Unit): Reading {
        val stored = frameTimesUs(context, uri, startUs, endUs)
        val (extractor, format) = openTrack(context, uri, "video/") ?: throw IOException("No video track found")
        var decoder: MediaCodec? = null
        try {
            format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
            val codec = startDecoder(format, surface = null).also { decoder = it }
            extractor.seekTo(stored.first(), MediaExtractor.SEEK_TO_PREVIOUS_SYNC)

            val info = MediaCodec.BufferInfo()
            val changes = ArrayList<FrameChange>()
            var previous: FloatArray? = null
            var read = 0
            var inputDone = false
            var movedAt = SystemClock.elapsedRealtime()
            while (read < stored.size) {
                checkpoint()
                if (!inputDone && extractor.feed(codec) { inputDone = true }) movedAt = SystemClock.elapsedRealtime()
                val buffer = codec.dequeueOutputBuffer(info, 5_000)
                if (buffer < 0) {
                    if (SystemClock.elapsedRealtime() - movedAt > STALL_MS) throw IOException("The video decoder stopped")
                    continue
                }
                movedAt = SystemClock.elapsedRealtime()
                if (info.size > 0 && abs(stored[read] - info.presentationTimeUs) <= 500) {
                    val picture = codec.getOutputImage(buffer) ?: throw IOException("The decoded picture cannot be read")
                    val grid = grid(picture) ?: throw IOException("The picture is too small to measure")
                    previous?.let { changes += BrightnessGrid.change(it, grid) }
                    previous = grid
                    read += 1
                }
                codec.releaseOutputBuffer(buffer, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
            }
            if (read < stored.size) throw IOException("The video could not be read completely")

            val times = stored.map { max(0L, it - startUs) / 1e6 }
            val fps = changes.size / max(0.001, times.last() - times.first())
            return Reading(FrameMotion(changes, fps), times)
        } finally {
            runCatching { decoder?.stop() }
            decoder?.release()
            extractor.release()
        }
    }

    private fun grid(picture: Image): FloatArray? {
        val area = picture.cropRect
        val plane = picture.planes[0]
        val pixels = plane.buffer
        val step = plane.pixelStride
        val start = pixels.position()
        // Pictures with 10 bits use two bytes for each value, and the second one holds the upper 8 bits.
        val wide = ByteArray(if (step > 1) area.width() * step else 0)
        return BrightnessGrid.of(area.width(), area.height()) { y, line ->
            pixels.position(start + (area.top + y) * plane.rowStride + area.left * step)
            if (step == 1) {
                pixels.get(line, 0, line.size)
            } else {
                // The last row can end right after its last value.
                pixels.get(wide, 0, minOf(wide.size, pixels.remaining()))
                for (x in line.indices) line[x] = wide[x * step + step - 1]
            }
        }
    }
}
