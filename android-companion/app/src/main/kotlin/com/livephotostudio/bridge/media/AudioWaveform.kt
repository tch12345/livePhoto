package com.livephotostudio.bridge.media

import android.content.Context
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import com.livephotostudio.bridge.domain.StudioVideoInfo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs

/** Lightweight mono peak amplitude envelope across a video's duration, normalized to 0..1. */
internal object AudioWaveform {
    const val BUCKETS = 96

    suspend fun load(context: Context, video: StudioVideoInfo, buckets: Int = BUCKETS): List<Float> =
        withContext(Dispatchers.IO) {
            if (video.durationMs <= 0L) return@withContext emptyList()
            val extractor = MediaExtractor()
            var codec: MediaCodec? = null
            try {
                extractor.setDataSource(context, Uri.parse(video.uriString), null)
                var audioTrack = -1
                var format: MediaFormat? = null
                for (index in 0 until extractor.trackCount) {
                    val candidate = extractor.getTrackFormat(index)
                    val mime = candidate.getString(MediaFormat.KEY_MIME) ?: continue
                    if (mime.startsWith("audio/")) {
                        audioTrack = index
                        format = candidate
                        break
                    }
                }
                if (audioTrack < 0 || format == null) return@withContext emptyList()
                val mime = format.getString(MediaFormat.KEY_MIME) ?: return@withContext emptyList()
                var sampleRate = if (format.containsKey(MediaFormat.KEY_SAMPLE_RATE)) format.getInteger(MediaFormat.KEY_SAMPLE_RATE) else 44_100
                var channels = if (format.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) format.getInteger(MediaFormat.KEY_CHANNEL_COUNT) else 1

                extractor.selectTrack(audioTrack)
                codec = MediaCodec.createDecoderByType(mime).apply {
                    configure(format, null, null, 0)
                    start()
                }
                val acc = PeakAccumulator(buckets = buckets.coerceIn(16, 240), durationUs = video.durationMs * 1000L)
                val info = MediaCodec.BufferInfo()
                var inputDone = false
                var outputDone = false
                val ctx = currentCoroutineContext()
                while (!outputDone && ctx.isActive) {
                    if (!inputDone) {
                        val inIdx = codec.dequeueInputBuffer(10_000L)
                        if (inIdx >= 0) {
                            val inBuf = codec.getInputBuffer(inIdx)
                            val read = if (inBuf != null) extractor.readSampleData(inBuf, 0) else -1
                            if (read < 0) {
                                codec.queueInputBuffer(inIdx, 0, 0, 0L, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                                inputDone = true
                            } else {
                                codec.queueInputBuffer(inIdx, 0, read, extractor.sampleTime.coerceAtLeast(0L), 0)
                                extractor.advance()
                            }
                        }
                    }
                    val outIdx = codec.dequeueOutputBuffer(info, 10_000L)
                    when {
                        outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                            val outFmt = codec.outputFormat
                            if (outFmt.containsKey(MediaFormat.KEY_SAMPLE_RATE)) sampleRate = outFmt.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                            if (outFmt.containsKey(MediaFormat.KEY_CHANNEL_COUNT)) channels = outFmt.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                        }
                        outIdx >= 0 -> {
                            if (info.size > 0) {
                                codec.getOutputBuffer(outIdx)?.let { outBuf ->
                                    acc.addPcm16(outBuf, info.offset, info.size, info.presentationTimeUs, sampleRate, channels)
                                }
                            }
                            codec.releaseOutputBuffer(outIdx, false)
                            if ((info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) outputDone = true
                        }
                    }
                }
                acc.finish()
            } catch (_: Throwable) {
                emptyList()
            } finally {
                runCatching { codec?.stop() }
                runCatching { codec?.release() }
                runCatching { extractor.release() }
            }
        }
}

/** Pure PCM-16 peak bucketer, unit-tested without Android media codecs. */
internal class PeakAccumulator(
    private val buckets: Int,
    private val durationUs: Long,
) {
    private val peaks = FloatArray(buckets.coerceIn(16, 240))
    private var hasSamples = false
    private var fallbackFrames = 0L

    fun addPcm16(
        buffer: ByteBuffer,
        offset: Int,
        size: Int,
        presentationTimeUs: Long,
        sampleRate: Int,
        channelCount: Int,
    ) {
        val rate = sampleRate.coerceAtLeast(1)
        val channels = channelCount.coerceAtLeast(1)
        val frameBytes = channels * 2
        val frames = size / frameBytes
        if (frames <= 0 || durationUs <= 0L) return
        val slice = buffer.duplicate().order(ByteOrder.LITTLE_ENDIAN)
        slice.position(offset)
        val baseUs = if (presentationTimeUs >= 0L) presentationTimeUs else fallbackFrames * 1_000_000L / rate
        fallbackFrames += frames
        hasSamples = true
        // Step through frames densely enough to catch peaks while keeping long videos fast.
        val stride = (frames / (peaks.size * 4)).coerceAtLeast(1)
        var frame = 0
        while (frame < frames) {
            val frameOffset = offset + frame * frameBytes
            var peak = 0
            for (ch in 0 until channels) {
                val sample = slice.getShort(frameOffset + ch * 2).toInt()
                val mag = abs(sample)
                if (mag > peak) peak = mag
            }
            val tUs = baseUs + frame.toLong() * 1_000_000L / rate
            val idx = ((tUs * peaks.size) / durationUs).toInt().coerceIn(0, peaks.lastIndex)
            val norm = peak / 32768f
            if (norm > peaks[idx]) peaks[idx] = norm
            frame += stride
        }
    }

    fun finish(): List<Float> {
        if (!hasSamples) return emptyList()
        var maxPeak = 0f
        for (p in peaks) if (p > maxPeak) maxPeak = p
        if (maxPeak > 0.001f) {
            val scale = maxOf(maxPeak, 0.05f)
            for (i in peaks.indices) peaks[i] = (peaks[i] / scale).coerceAtMost(1f)
        }
        return peaks.toList()
    }
}
