package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaCodecList
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import android.opengl.GLES20
import android.os.Build
import android.os.Handler
import android.os.SystemClock
import android.view.Surface
import com.livephotostudio.bridge.domain.FrameGroups
import com.livephotostudio.bridge.domain.isCutOff
import com.livephotostudio.bridge.domain.uprightMatrix
import java.io.Closeable
import java.io.FileInputStream
import java.io.IOException
import java.nio.ByteBuffer
import kotlin.math.abs

internal const val STALL_MS = 10_000L

internal fun MediaFormat.number(key: String): Int? = if (containsKey(key)) runCatching { getInteger(key) }.getOrNull() else null

/** Opens a video and selects its first track of a kind, such as "video/". Returns null without such a track. */
internal fun openTrack(context: Context, uri: Uri, kind: String): Pair<MediaExtractor, MediaFormat>? {
    val extractor = MediaExtractor()
    try {
        extractor.setDataSource(context, uri, null)
        for (index in 0 until extractor.trackCount) {
            val format = extractor.getTrackFormat(index)
            if (format.getString(MediaFormat.KEY_MIME)?.startsWith(kind) == true) {
                extractor.selectTrack(index)
                return extractor to format
            }
        }
    } catch (e: Exception) {
        extractor.release()
        throw e
    }
    extractor.release()
    return null
}

/**
 * The stored times (µs) of the frames shown from [startUs] up to [endUs], in order. The first one is the frame on
 * screen at the start. A file that was cut off inside this part is an error.
 */
internal fun frameTimesUs(context: Context, uri: Uri, startUs: Long, endUs: Long): List<Long> {
    val (extractor, _) = openTrack(context, uri, "video/") ?: throw IOException("No video track found")
    val times = sortedSetOf<Long>()
    var reachedEnd = false
    try {
        extractor.seekTo(startUs, MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
        while (extractor.sampleTime >= 0) {
            times += extractor.sampleTime
            // Frames are stored in decoding order, so earlier ones can still follow.
            if (extractor.sampleTime > endUs + 1_000_000) break
            if (extractor.sampleTime >= endUs) reachedEnd = true
            if (!extractor.advance()) break
        }
    } finally {
        extractor.release()
    }
    val first = times.floor(startUs + 500) ?: times.firstOrNull()
    val shown = times.filter { first != null && it >= first && it < endUs - 500 }
    if (shown.isEmpty()) throw IOException("No frames in this part of the video")
    if (!reachedEnd && shown.last() < endUs - 100_000 && fileIsCutOff(context, uri)) {
        throw IOException("The video file is incomplete")
    }
    return shown
}

/** The stored time of the frame on screen at a moment. */
internal fun frameOnScreenUs(context: Context, uri: Uri, atUs: Long): Long = frameTimesUs(context, uri, atUs, atUs + 1000).first()

private fun fileIsCutOff(context: Context, uri: Uri): Boolean = readParts(context, uri, ::isCutOff) ?: false

/** Gives [use] the length of a file and a way to read bytes at a place. Returns null when the file cannot be read. */
internal fun <T> readParts(context: Context, uri: Uri, use: (Long, (Long, Int) -> ByteArray?) -> T): T? = runCatching {
    context.contentResolver.openFileDescriptor(uri, "r")?.use { file ->
        FileInputStream(file.fileDescriptor).channel.use { channel ->
            use(file.statSize) { at, count ->
                val bytes = ByteBuffer.allocate(count)
                val got = channel.read(bytes, at)
                if (got < 0) null else bytes.array().copyOf(got)
            }
        }
    }
}.getOrNull()

/** Starts a decoder of this phone that accepts the format. [configured] is called before it starts. */
internal fun startDecoder(format: MediaFormat, surface: Surface?, configured: (MediaCodec) -> Unit = {}): MediaCodec {
    val mime = format.getString(MediaFormat.KEY_MIME)!!
    val all = MediaCodecList(MediaCodecList.REGULAR_CODECS)
    val names = listOfNotNull(all.findDecoderForFormat(format)) + all.codecInfos
        .filter { !it.isEncoder && it.supportedTypes.any { type -> type.equals(mime, ignoreCase = true) } }
        .map { it.name }
    var problem: Exception? = null
    for (name in names.distinct()) {
        var codec: MediaCodec? = null
        try {
            codec = MediaCodec.createByCodecName(name)
            codec.configure(format, surface, null, 0)
            configured(codec)
            codec.start()
            return codec
        } catch (e: Exception) {
            problem = e
            codec?.release()
        }
    }
    throw IOException("This phone cannot decode $mime", problem)
}

/** Gives a decoder the next piece of the file, if it has room. Returns whether it did. */
internal fun MediaExtractor.feed(codec: MediaCodec, onEnd: () -> Unit): Boolean {
    val index = codec.dequeueInputBuffer(0)
    if (index < 0) return false
    val size = readSampleData(codec.getInputBuffer(index)!!, 0)
    if (size < 0) {
        codec.queueInputBuffer(index, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
        onEnd()
    } else {
        codec.queueInputBuffer(index, 0, size, sampleTime, 0)
        advance()
    }
    return true
}

/**
 * Decodes one part of a video in order and hands out its frames as upright pictures. Moments must not go back,
 * except through [restart]. With an `order` the frames are shown in that order instead. Everything here belongs to the thread of the current [GlContext].
 */
internal class VideoFrames(
    context: Context,
    uri: Uri,
    startUs: Long,
    endUs: Long,
    width: Int,
    height: Int,
    /** From [uprightMatrix]. */
    private val upright: FloatArray,
    mipmaps: Boolean,
    callbacks: Handler,
    /** The frames to use. Others in this part of the video are left out. */
    private val storedTimes: List<Long> = frameTimesUs(context, uri, startUs, endUs),
    /** When each of them is shown, in seconds from the start. With an [order], one time for each of its places. */
    val times: List<Double> = storedTimes.map { maxOf(0L, it - startUs) / 1e6 },
    /** Which of [storedTimes] is shown at each place, for a clip that does not play forward. */
    order: List<Int>? = null,
) : Closeable {

    private val opened = openTrack(context, uri, "video/") ?: throw IOException("No video track found")
    private val extractor = opened.first
    private val program = GlProgram(GlShaders.DECODED)
    private val stored = FloatArray(16)
    private val texture = IntArray(1).also { GLES20.glGenTextures(1, it, 0) }[0]
    private val surfaceTexture = SurfaceTexture(texture)
    private val surface = Surface(surfaceTexture)
    private var decoder: MediaCodec? = null
    private var transfer = 0

    private val lock = Object()
    private var arrived = false

    private val pictures =
        List(if (order == null) 2 else FrameGroups.poolSize(width, height)) { GlPicture(width, height, mipmaps) }
    private val groups = order?.let { FrameGroups(it, pictures, ::decodeGroup) }
    private var current = pictures[0]
    private var upcoming = pictures[1]
    private var currentIndex = -1
    private var upcomingIndex = -1
    private var inputDone = false
    private var outputDone = false
    /** The last frame that was taken from the decoder. */
    private var decodedUs = -1L
    private val info = MediaCodec.BufferInfo()

    init {
        surfaceTexture.setOnFrameAvailableListener({
            synchronized(lock) {
                arrived = true
                lock.notifyAll()
            }
        }, callbacks)
        try {
            val format = opened.second
            val source = format.number(MediaFormat.KEY_COLOR_TRANSFER)
            val isHdr = source == MediaFormat.COLOR_TRANSFER_HLG || source == MediaFormat.COLOR_TRANSFER_ST2084
            format.setInteger(MediaFormat.KEY_ROTATION, 0) // the shader turns the picture
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                format.setInteger(MediaFormat.KEY_ALLOW_FRAME_DROP, 0)
                if (isHdr) format.setInteger(MediaFormat.KEY_COLOR_TRANSFER_REQUEST, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
            }
            decoder = startDecoder(format, surface) { codec ->
                val converts = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
                    codec.inputFormat.number(MediaFormat.KEY_COLOR_TRANSFER_REQUEST) == MediaFormat.COLOR_TRANSFER_SDR_VIDEO
                transfer = if (!isHdr || converts) 0 else if (source == MediaFormat.COLOR_TRANSFER_HLG) 1 else 2
            }
            begin()
        } catch (e: Exception) {
            close()
            throw e
        }
    }

    private fun seekTo(timeUs: Long) {
        extractor.seekTo(timeUs, MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
        inputDone = false
        outputDone = false
    }

    private fun begin() {
        if (groups != null) {
            current = groups.picture(0, kept = null)
            currentIndex = 0
            readUpcoming()
            return
        }
        seekTo(storedTimes.first())
        currentIndex = decodeInto(current)
        if (currentIndex < 0) throw IOException("The video has no pictures here")
        upcomingIndex = decodeInto(upcoming)
    }

    /** Goes back to the first frame. */
    fun restart() {
        decoder!!.flush()
        begin()
    }

    /** The frame on screen at [time], with a part of the next one when [blended]. */
    fun show(time: Double, blended: Boolean): ShownFrame {
        while (upcomingIndex >= 0 && times[upcomingIndex] <= time + 0.001) advance()
        if (!blended || upcomingIndex < 0) return ShownFrame(current, current, 0f)
        val from = times[currentIndex]
        val share = ((time - from) / (times[upcomingIndex] - from)).coerceIn(0.0, 1.0)
        return ShownFrame(current, upcoming, if (share > 0.02) share.toFloat() else 0f)
    }

    private fun advance() {
        val old = current
        current = upcoming
        currentIndex = upcomingIndex
        upcoming = old
        readUpcoming()
    }

    private fun readUpcoming() {
        if (groups == null) {
            upcomingIndex = decodeInto(upcoming)
        } else if (currentIndex + 1 < groups.size) {
            upcoming = groups.picture(currentIndex + 1, kept = current)
            upcomingIndex = currentIndex + 1
        } else {
            upcomingIndex = -1
        }
    }

    /** Decodes some of [storedTimes], in rising order. A missing one is an error. */
    private fun decodeGroup(frames: List<Int>, into: List<GlPicture>) {
        val wanted = frames.map { storedTimes[it] }
        // Going on forwards needs no way back to a key frame.
        if (decodedUs < 0 || wanted.first() <= decodedUs + 500 || outputDone) {
            if (decodedUs >= 0) decoder!!.flush()
            seekTo(wanted.first())
        }
        for ((place, picture) in into.withIndex()) {
            if (decodeInto(picture, wanted) != place) throw IOException("The video could not be read completely")
        }
    }

    /** Decodes what is left. A decoder that stopped early must not look like a finished video. */
    fun finish() {
        if (groups != null) return // every frame was looked for by its time
        while (upcomingIndex >= 0) {
            currentIndex = upcomingIndex
            upcomingIndex = decodeInto(null)
        }
        if (times[currentIndex] < times.last() - 0.1) throw IOException("The video could not be read completely")
    }

    /** Decodes the next wanted frame and returns its place in [wantedUs], or -1 at the end. null only counts it. */
    private fun decodeInto(picture: GlPicture?, wantedUs: List<Long> = storedTimes): Int {
        val codec = decoder!!
        var movedAt = SystemClock.elapsedRealtime()
        while (!outputDone) {
            if (!inputDone && extractor.feed(codec) { inputDone = true }) movedAt = SystemClock.elapsedRealtime()
            val buffer = codec.dequeueOutputBuffer(info, 5_000)
            if (buffer >= 0) {
                movedAt = SystemClock.elapsedRealtime()
                val time = info.presentationTimeUs
                val isEnd = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                val isPicture = info.size > 0 || !isEnd
                if (isEnd || time > wantedUs.last() + 500) outputDone = true
                val index = if (isPicture) wantedUs.indexOfFirst { abs(it - time) <= 500 } else -1
                val wanted = index >= 0
                codec.releaseOutputBuffer(buffer, wanted && picture != null)
                if (wanted) {
                    decodedUs = time
                    if (picture != null) copyInto(picture)
                    return index
                }
            } else if (SystemClock.elapsedRealtime() - movedAt > STALL_MS) {
                throw IOException("The video decoder stopped")
            }
        }
        return -1
    }

    private fun copyInto(picture: GlPicture) {
        synchronized(lock) {
            val until = SystemClock.elapsedRealtime() + STALL_MS
            while (!arrived) {
                val left = until - SystemClock.elapsedRealtime()
                if (left <= 0) throw IOException("A decoded picture did not arrive")
                lock.wait(left)
            }
            arrived = false
        }
        surfaceTexture.updateTexImage()
        surfaceTexture.getTransformMatrix(stored)
        picture.drawInto(clear = false) {
            program.use()
            program.picture("picture", 0, texture, GlShaders.DECODED_TARGET)
            program.set("stored", stored)
            program.set("upright", upright)
            program.set("transfer", transfer)
            program.fill(FrameComposer.whole(picture), picture.width, picture.height)
        }
        checkGl("copy picture")
    }

    override fun close() {
        runCatching { decoder?.stop() }
        decoder?.release()
        extractor.release()
        surfaceTexture.setOnFrameAvailableListener(null)
        surface.release()
        surfaceTexture.release()
        program.close()
        pictures.forEach { it.close() }
        GLES20.glDeleteTextures(1, intArrayOf(texture), 0)
    }
}
