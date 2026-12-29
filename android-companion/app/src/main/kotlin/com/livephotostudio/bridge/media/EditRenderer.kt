package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.view.Surface
import com.livephotostudio.bridge.domain.ClipEdit
import com.livephotostudio.bridge.domain.LockScreen
import com.livephotostudio.bridge.domain.PixelSize
import com.livephotostudio.bridge.domain.Playback
import com.livephotostudio.bridge.domain.StudioTrimPlan
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.evenlySpaced
import com.livephotostudio.bridge.domain.panelStartOffset
import com.livephotostudio.bridge.domain.turned
import com.livephotostudio.bridge.domain.uprightMatrix
import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.roundToLong

internal class RenderedClip(val coverJpeg: ByteArray, val coverSec: Double)

/**
 * Writes a clip once: frames are decoded, placed with OpenGL and encoded, and the sound is copied.
 * Uses only the Android SDK. A clip that needs no change never comes here, see [VideoMotionPhotoCreator].
 */
internal object EditRenderer {

    /** [checkpoint] throws when the work was cancelled. Blocks, and must stay on one thread because of OpenGL. */
    fun render(
        context: Context,
        video: StudioVideoInfo,
        plan: StudioTrimPlan,
        edit: ClipEdit,
        size: PixelSize,
        /** Times of the frames to leave out, in seconds from the start: one list for each video, the main one first. */
        repeats: List<List<Double>>,
        removeSound: Boolean,
        output: File,
        checkpoint: () -> Unit,
        onProgress: (Float) -> Unit,
    ): RenderedClip {
        val main = edit.turned(video)
        val startUs = plan.startMs * 1000
        val lengthUs = plan.clipDurationMs * 1000
        val length = lengthUs / 1e6
        val outLength = edit.outputDuration(length)
        val isWakePack = edit.wakeFit == com.livephotostudio.bridge.domain.WakeFit.WAKE
        val timeScale = edit.timeScale(length)
        val condensing = isWakePack || timeScale > 1.005
        val outLengthUs = (outLength * 1e6).roundToLong()
        val meets = edit.isCollage && repeats.any { it.isNotEmpty() }
        val clip = ClipFrames(context, video, plan, edit, repeats.first(), meets)
        val frames = clip.output
        val isReordered = edit.direction != Playback.FORWARD
        var coverJpeg: ByteArray? = null

        val callbacks = HandlerThread("studio-frames").apply { start() }
        val open = ArrayList<Closeable>()
        fun <T : Closeable> T.kept(): T = also { open += it }
        try {
            val movie = MovieWriter(context, video, startUs, outLengthUs, frames.times.size / outLength, size, removeSound || condensing, output).kept()
            val gl = GlContext(movie.surface).kept()
            val videos = listOf(main) + edit.collageVideos
            val composer = FrameComposer(edit, videos, size).kept()
            // Several frames of a clip in another order are in memory at once, so a large video is halved. Its cover is read before,
            // at its full size and by the same way, because two decoders of a large video may be too many.
            val isHalvedForGroups = isReordered && !edit.usesCanvas &&
                max(main.displayWidth, main.displayHeight).let { it <= 4096 && it >= 2 * max(size.width, size.height) }
            if (isHalvedForGroups) {
                openFrames(
                    context, main, 1, gl.hasMipmaps, Handler(callbacks.looper), startUs, lengthUs,
                    MainFrames(listOf(clip.coverUs), listOf(0.0), null), emptyList(),
                ).use { coverJpeg = jpeg(it.show(0.0, blended = false).first.toBitmap()) }
            }
            val clipCover = plan.keyframeOffsetSec.coerceIn(0.0, length)
            val sources = videos.mapIndexed { index, one ->
                // Halving first keeps large videos sharp and small in memory. Without framing the cover keeps the full
                // size of the video, as long as OpenGL can hold it.
                val isHalved = if (edit.usesCanvas) {
                    edit.drawn(index, one).width <= one.displayWidth * 0.5
                } else {
                    isHalvedForGroups || max(one.displayWidth, one.displayHeight) > 4096
                }
                val divider = if (isHalved) 2 else 1
                val customCover = if (edit.isCollage) edit.panels.getOrNull(index)?.coverSec else null
                val dur = max(0.1, one.durationMs / 1000.0)
                val startOffset = if (customCover != null) panelStartOffset(customCover, clipCover, dur) else 0.0
                val useMainTimeline = index == 0 && customCover == null
                Source(
                    openFrames(
                        context, one, divider, gl.hasMipmaps, Handler(callbacks.looper), startUs,
                        lengthUs,
                        if (useMainTimeline) MainFrames(clip.usedUs, frames.sources, frames.order.takeIf { isReordered }) else null,
                        repeats.getOrElse(index) { emptyList() },
                        fullVideo = customCover != null,
                    ).kept(),
                    // The main video ends together with the clip unless phase-shifted for a custom cover frame.
                    if (useMainTimeline) Double.POSITIVE_INFINITY else dur,
                    startOffset = startOffset,
                )
            }

            val outCover = edit.outputCover(length, plan.keyframeOffsetSec)
            val wakeLead = outCover - ClipEdit.WAKE_WINDOW_SEC
            val srcCover = plan.keyframeOffsetSec.coerceIn(0.0, length)
            frames.times.forEachIndexed { index, time ->
                checkpoint()
                val moment = if (isWakePack) {
                    val splitPoint = srcCover * 0.08
                    if (time < wakeLead) {
                        if (wakeLead > 0.0) (time / wakeLead) * splitPoint else 0.0
                    } else if (time <= outCover) {
                        val u = ((time - wakeLead) / ClipEdit.WAKE_WINDOW_SEC).coerceIn(0.0, 1.0)
                        splitPoint + (srcCover - splitPoint) * (if (edit.changesSpeed) edit.curve.progress(edit.strength, u) else u)
                    } else {
                        val tail = max(0.001, outLength - outCover)
                        val u = ((time - outCover) / tail).coerceIn(0.0, 1.0)
                        srcCover + (length - srcCover) * (if (edit.changesSpeed) edit.curve.afterCover.progress(edit.strength, u) else u)
                    }
                } else {
                    edit.sourceTime(outLength, frames.cover, time) * timeScale
                }
                // The cover stays one real frame, never a mix of two.
                val blended = frames.blended && index != frames.coverIndex
                val shown = sources.map { it.show(moment, blended) }
                composer.compose(shown)
                if (index == frames.coverIndex && coverJpeg == null) {
                    coverJpeg = jpeg((if (edit.usesCanvas) composer.canvas else shown[0].first).toBitmap())
                }
                composer.toScreen()
                checkGl("write picture")
                gl.send((time * 1e6).roundToLong())
                movie.drain()
                onProgress((index + 1f) / frames.times.size)
            }
            sources.forEach { it.frames.finish() }
            movie.finish()
        } finally {
            // Closed from the last opened to the first: decoders, pictures, OpenGL, encoder.
            open.asReversed().forEach { runCatching { it.close() } }
            callbacks.quitSafely()
        }
        verify(output, size, frames.times)
        return RenderedClip(coverJpeg ?: throw IOException("The main frame is missing"), frames.cover)
    }

    /** The used frames of the main video, when they are shown and, if not forward, in which order. */
    private class MainFrames(val storedUs: List<Long>, val shown: List<Double>, val order: List<Int>?)

    /** The other videos of a collage (or a phase-shifted panel) have no [main] and start at their beginning. */
    private fun openFrames(
        context: Context,
        video: StudioVideoInfo,
        divider: Int,
        mipmaps: Boolean,
        callbacks: Handler,
        startUs: Long,
        lengthUs: Long,
        main: MainFrames?,
        repeated: List<Double>,
        fullVideo: Boolean = false,
    ): VideoFrames {
        val uri = Uri.parse(video.uriString)
        val width = max(1, video.displayWidth / divider)
        val height = max(1, video.displayHeight / divider)
        val upright = uprightMatrix(video.normalizedRotation, video.turn)
        return if (main != null) {
            VideoFrames(
                context, uri, startUs, startUs + lengthUs, width, height, upright, mipmaps, callbacks,
                main.storedUs, main.shown, main.order,
            )
        } else {
            val endUs = if (fullVideo) video.durationMs * 1000 else minOf(lengthUs, video.durationMs * 1000)
            val stored = frameTimesUs(context, uri, 0L, endUs)
            val used = stored.filter { time -> repeated.none { abs(it - time / 1e6) < 0.001 } }.ifEmpty { stored }
            val times = used.map { it / 1e6 }
            val shown = if (used.size < stored.size) evenlySpaced(times, times.first(), endUs / 1e6) else times
            VideoFrames(context, uri, 0L, endUs, width, height, upright, mipmaps, callbacks, used, shown)
        }
    }

    /** A video that starts again when it is shorter than the clip, or when phase-shifted for a custom resting frame. */
    private class Source(
        val frames: VideoFrames,
        private val length: Double,
        private val startOffset: Double = 0.0,
    ) {
        private var round = 0

        fun show(time: Double, blended: Boolean): ShownFrame {
            val shifted = time + startOffset
            val wanted = (shifted / length).toInt()
            if (wanted != round) {
                frames.finish()
                frames.restart()
                round = wanted
            }
            return frames.show(if (round == 0) shifted else shifted - round * length, blended)
        }
    }

    private fun jpeg(picture: Bitmap): ByteArray {
        val bytes = ByteArrayOutputStream(512 * 1024)
        val done = picture.compress(Bitmap.CompressFormat.JPEG, 95, bytes)
        picture.recycle()
        if (!done) throw IOException("Could not write the main frame")
        return bytes.toByteArray()
    }

    /** Reopens the movie: its size and every frame, with its time, must be right. */
    private fun verify(file: File, wantedSize: PixelSize, wanted: List<Double>) {
        val extractor = MediaExtractor()
        try {
            extractor.setDataSource(file.absolutePath)
            val track = (0 until extractor.trackCount).firstOrNull {
                extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith("video/") == true
            } ?: throw IOException("The new video has no pictures")
            val format = extractor.getTrackFormat(track)
            val size = PixelSize(format.number(MediaFormat.KEY_WIDTH) ?: 0, format.number(MediaFormat.KEY_HEIGHT) ?: 0)
            if (size != wantedSize) throw IOException("The new video has a wrong size: $size")
            extractor.selectTrack(track)
            val times = ArrayList<Double>()
            while (extractor.sampleTime >= 0) {
                times += extractor.sampleTime / 1e6
                if (!extractor.advance()) break
            }
            times.sort()
            if (times.size != wanted.size) throw IOException("The new video has ${times.size} of ${wanted.size} frames")
            if (times.zip(wanted).any { (a, b) -> abs(a - b) > 0.001 }) throw IOException("The new video has wrong frame times")
        } finally {
            extractor.release()
        }
    }
}

/** Encodes what is drawn on [surface] and copies the sound of the main video, if wanted, into the same MP4 file. */
private class MovieWriter(
    context: Context,
    video: StudioVideoInfo,
    private val startUs: Long,
    private val lengthUs: Long,
    fps: Double,
    private val size: PixelSize,
    removeSound: Boolean,
    output: File,
) : Closeable {
    private val sound: Pair<MediaExtractor, MediaFormat>? =
        if (removeSound) null else openTrack(context, Uri.parse(video.uriString), "audio/")
    private var muxer: MediaMuxer? = null
    private var encoder: MediaCodec? = null
    lateinit var surface: Surface
        private set
    private var videoTrack = -1
    private var soundTrack = -1
    private var ended = false
    private val info = MediaCodec.BufferInfo()
    private val soundBuffer: ByteBuffer by lazy {
        ByteBuffer.allocate(max(256 * 1024, sound?.second?.number(MediaFormat.KEY_MAX_INPUT_SIZE) ?: 0))
    }

    init {
        try {
            muxer = MediaMuxer(output.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            encoder = startEncoder(fps)
        } catch (e: Exception) {
            close()
            throw e
        }
    }

    /** HEVC like the desktop apps, or H.264 on a phone that cannot encode it. */
    private fun startEncoder(fps: Double): MediaCodec {
        val wanted = LockScreen.ENCODED_BIT_RATE
        val all = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { it.isEncoder }
        val candidates = listOf(MediaFormat.MIMETYPE_VIDEO_HEVC, MediaFormat.MIMETYPE_VIDEO_AVC).flatMap { mime ->
            all.filter { codec -> codec.supportedTypes.any { it.equals(mime, ignoreCase = true) } }.map { it to mime }
        }.sortedBy { (codec, mime) ->
            // A software encoder comes last, and there H.264 is the faster one.
            if (!isSoftware(codec)) 0 else if (mime == MediaFormat.MIMETYPE_VIDEO_AVC) 1 else 2
        }
        var problem: Exception? = null
        for ((codec, mime) in candidates) {
            var opened: MediaCodec? = null
            var input: Surface? = null
            try {
                val limits = codec.getCapabilitiesForType(mime).videoCapabilities
                if (!limits.isSizeSupported(size.width, size.height)) continue
                val format = MediaFormat.createVideoFormat(mime, size.width, size.height).apply {
                    setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                    setInteger(MediaFormat.KEY_BIT_RATE, limits.bitrateRange.clamp(wanted))
                    setInteger(MediaFormat.KEY_FRAME_RATE, max(24, fps.roundToInt()))
                    setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
                    setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
                    setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
                    setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                    // Without reordered frames the main frame is easy to find for every gallery.
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                }
                opened = MediaCodec.createByCodecName(codec.name)
                opened.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                input = opened.createInputSurface()
                opened.start()
                surface = input
                return opened
            } catch (e: Exception) {
                problem = e
                input?.release()
                opened?.release()
            }
        }
        throw IOException("This phone cannot write the edited video", problem)
    }

    private fun isSoftware(codec: MediaCodecInfo): Boolean = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        !codec.isHardwareAccelerated
    } else {
        codec.name.startsWith("OMX.google.") || codec.name.startsWith("c2.android.")
    }

    /** Takes what the encoder has finished. */
    fun drain() {
        while (takeOne(0)) Unit
    }

    fun finish() {
        encoder!!.signalEndOfInputStream()
        var movedAt = SystemClock.elapsedRealtime()
        while (!ended) {
            if (takeOne(10_000)) {
                movedAt = SystemClock.elapsedRealtime()
            } else if (SystemClock.elapsedRealtime() - movedAt > 10_000) {
                throw IOException("The video encoder stopped")
            }
        }
        if (videoTrack < 0) throw IOException("The encoder wrote nothing")
        copySound(lengthUs)
        // An empty last sample gives the last frame its full length.
        info.set(0, 0, lengthUs, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
        runCatching { muxer!!.writeSampleData(videoTrack, ByteBuffer.allocate(0), info) }
        val done = muxer!!
        muxer = null
        try {
            done.stop()
        } finally {
            done.release()
        }
    }

    private fun takeOne(waitUs: Long): Boolean {
        val codec = encoder!!
        val index = codec.dequeueOutputBuffer(info, waitUs)
        if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
            val writer = muxer!!
            videoTrack = writer.addTrack(codec.outputFormat)
            sound?.let { (extractor, format) ->
                // MP4 cannot hold every kind of sound; such a clip is silent, as when it is copied.
                soundTrack = runCatching { writer.addTrack(format) }.getOrDefault(-1)
                extractor.seekTo(startUs, MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
            }
            writer.start()
            return true
        }
        if (index < 0) return false
        if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) ended = true
        if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
            val at = info.presentationTimeUs
            muxer!!.writeSampleData(videoTrack, codec.getOutputBuffer(index)!!, info)
            copySound(at)
        }
        codec.releaseOutputBuffer(index, false)
        return true
    }

    /** Copies the sound up to a moment of the clip, so sound and pictures lie next to each other in the file. */
    private fun copySound(untilUs: Long) {
        if (soundTrack < 0) return
        val extractor = sound!!.first
        val sample = MediaCodec.BufferInfo()
        while (true) {
            val at = extractor.sampleTime - startUs
            if (extractor.sampleTime < 0 || at >= minOf(untilUs, lengthUs)) return
            if (at >= 0) {
                soundBuffer.clear()
                val size = extractor.readSampleData(soundBuffer, 0)
                if (size < 0) return
                sample.set(0, size, at, MediaCodec.BUFFER_FLAG_KEY_FRAME)
                muxer!!.writeSampleData(soundTrack, soundBuffer, sample)
            }
            if (!extractor.advance()) return
        }
    }

    override fun close() {
        sound?.first?.release()
        runCatching { encoder?.stop() }
        encoder?.release()
        if (::surface.isInitialized) surface.release()
        muxer?.let { unfinished -> runCatching { unfinished.release() } }
        muxer = null
    }
}
