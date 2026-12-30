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
import com.livephotostudio.core.FrameChange
import com.livephotostudio.core.FrameMotion
import com.livephotostudio.bridge.domain.FrameScan
import com.livephotostudio.core.ScannedFrame
import com.livephotostudio.core.analyzeMotion
import com.livephotostudio.core.bestMoment
import java.io.IOException
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** Decodes frames to measure them, without drawing them. */
internal object MotionMeter {
    /** [times] are seconds from the start of the clip, as in [EditRenderer]. */
    class Reading(val motion: FrameMotion, times: List<Double>) {
        val repeatedTimes: List<Double> = motion.repeated.map { times[it] }
    }

    /** Blocks. [checkpoint] throws when the work was cancelled. */
    fun measure(context: Context, uri: Uri, startUs: Long, endUs: Long, checkpoint: () -> Unit): Reading {
        val changes = ArrayList<FrameChange>()
        var previous: FloatArray? = null
        val stored = forEachPicture(context, uri, startUs, endUs, checkpoint) { _, _, picture ->
            val grid = BrightnessGrid.of(picture.cropRect.width(), picture.cropRect.height(), rows(picture))
                ?: throw IOException("The picture is too small to measure")
            previous?.let { changes += BrightnessGrid.change(it, grid) }
            previous = grid
        }
        val times = stored.map { max(0L, it - startUs) / 1e6 }
        val fps = changes.size / max(0.001, times.last() - times.first())
        return Reading(analyzeMotion(changes, fps), times)
    }

    /** Looks quickly through the beginning of a video, for [bestMoment]. Blocks, and stops through [checkpoint]. */
    fun scan(context: Context, uri: Uri, durationMs: Long, checkpoint: () -> Unit): List<ScannedFrame> {
        val scan = FrameScan()
        val endUs = min(durationMs * 1000L, (FrameScan.SECONDS * 1e6).toLong())
        forEachPicture(context, uri, 0L, endUs, checkpoint, wanted = { scan.wants(it / 1e6) }) { timeUs, isFullRange, picture ->
            val gray = BrightnessGrid.shrunk(
                picture.cropRect.width(), picture.cropRect.height(), FrameScan.COLUMNS, FrameScan.ROWS, rows(picture),
            )
            // Video usually stores black as 16 and white as 235. The other apps measure with 0 to 255.
            if (!isFullRange) for (index in gray.indices) gray[index] = ((gray[index] - 16) * 255 / 219).coerceIn(0f, 255f)
            scan.add(timeUs / 1e6, gray)
        }
        return scan.frames
    }

    /**
     * Decodes a part of a video in order and hands out the [wanted] pictures with their stored time (µs), and whether
     * their brightness uses all values of 0-255. Returns the times of all frames.
     */
    private fun forEachPicture(
        context: Context,
        uri: Uri,
        startUs: Long,
        endUs: Long,
        checkpoint: () -> Unit,
        wanted: (Long) -> Boolean = { true },
        use: (Long, Boolean, Image) -> Unit,
    ): List<Long> {
        val stored = frameTimesUs(context, uri, startUs, endUs)
        val (extractor, format) = openTrack(context, uri, "video/") ?: throw IOException("No video track found")
        var decoder: MediaCodec? = null
        try {
            format.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
            val isFullRange = format.number(MediaFormat.KEY_COLOR_RANGE) == MediaFormat.COLOR_RANGE_FULL
            val codec = startDecoder(format, surface = null).also { decoder = it }
            extractor.seekTo(stored.first(), MediaExtractor.SEEK_TO_PREVIOUS_SYNC)

            val info = MediaCodec.BufferInfo()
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
                    if (wanted(stored[read])) {
                        val picture = codec.getOutputImage(buffer) ?: throw IOException("The decoded picture cannot be read")
                        use(stored[read], isFullRange, picture)
                    }
                    read += 1
                }
                codec.releaseOutputBuffer(buffer, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
            }
            if (read < stored.size) throw IOException("The video could not be read completely")
            return stored
        } finally {
            runCatching { decoder?.stop() }
            decoder?.release()
            extractor.release()
        }
    }

    /** Reads the brightness of one row of a picture. */
    private fun rows(picture: Image): (Int, ByteArray) -> Unit {
        val area = picture.cropRect
        val plane = picture.planes[0]
        val pixels = plane.buffer
        val step = plane.pixelStride
        val start = pixels.position()
        // Pictures with 10 bits use two bytes for each value, and the second one holds the upper 8 bits.
        val wide = ByteArray(if (step > 1) area.width() * step else 0)
        return { y, line ->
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
