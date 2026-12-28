package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import com.livephotostudio.bridge.domain.StudioVideoInfo
import java.io.Closeable
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Small frames of a video for the preview, ready to be drawn at any speed. Times are seconds from its start. */
class PreviewClip(val times: List<Double>, val frames: List<Bitmap>, val backdrops: List<Bitmap>) {

    /** The frame on screen at [time], and how much of the next one is mixed in. */
    fun at(time: Double): Pair<Int, Float> {
        val index = times.indexOfLast { it <= time + 0.001 }.coerceAtLeast(0)
        if (index == times.lastIndex) return index to 0f
        return index to ((time - times[index]) / (times[index + 1] - times[index])).coerceIn(0.0, 1.0).toFloat()
    }
}

/** Decodes the frames for the preview with the same steps as [EditRenderer]. */
internal object PreviewLoader {
    /** More frames than this a second cannot be seen in a small preview. */
    private const val SHORTEST_STEP = 1 / 31.0

    fun load(
        context: Context,
        video: StudioVideoInfo,
        startUs: Long,
        endUs: Long,
        longSide: Int,
        withBackdrops: Boolean,
        checkpoint: () -> Unit,
    ): PreviewClip {
        val callbacks = HandlerThread("studio-preview").apply { start() }
        val open = ArrayList<Closeable>()
        fun <T : Closeable> T.kept(): T = also { open += it }
        try {
            val gl = GlContext(null).kept()
            val shrink = min(1.0, longSide.toDouble() / max(video.displayWidth, video.displayHeight))
            val divider = if (shrink <= 0.5) 2 else 1
            val source = VideoFrames(
                context, Uri.parse(video.uriString), startUs, endUs,
                width = max(1, video.displayWidth / divider),
                height = max(1, video.displayHeight / divider),
                rotationDegrees = video.normalizedRotation,
                mipmaps = gl.hasMipmaps,
                callbacks = Handler(callbacks.looper),
            ).kept()
            val small = GlPicture(
                max(1, (video.displayWidth * shrink).roundToInt()),
                max(1, (video.displayHeight * shrink).roundToInt()),
            ).kept()
            val mixer = GlProgram(GlShaders.MIX).kept()

            val times = ArrayList<Double>()
            val frames = ArrayList<Bitmap>()
            val backdrops = ArrayList<Bitmap>()
            source.times.forEachIndexed { index, time ->
                checkpoint()
                val shown = source.show(time, blended = false)
                // The last one is the main frame, so it is always kept.
                if (times.isNotEmpty() && time - times.last() < SHORTEST_STEP && index != source.times.lastIndex) return@forEachIndexed
                small.drawInto(clear = false) {
                    mixer.use()
                    mixer.picture("first", 0, shown.first.texture)
                    mixer.picture("second", 1, shown.first.texture)
                    mixer.set("share", 0f)
                    mixer.set("light", 1f)
                    mixer.fill(FrameComposer.whole(small), small.width, small.height)
                }
                val picture = small.toBitmap()
                times += time
                frames += picture
                if (withBackdrops) backdrops += blurredBackdrop(picture)
            }
            return PreviewClip(times, frames, backdrops)
        } finally {
            open.asReversed().forEach { runCatching { it.close() } }
            callbacks.quitSafely()
        }
    }
}

/** The blurred background of the preview: the filled picture, 16 times smaller than on the canvas. */
internal fun blurredBackdrop(picture: Bitmap): Bitmap {
    val fill = max(884.0 / picture.width, 1920.0 / picture.height) / 16
    val width = max(1, (picture.width * fill).roundToInt())
    val height = max(1, (picture.height * fill).roundToInt())
    val small = Bitmap.createScaledBitmap(picture, width, height, true)
    val pixels = IntArray(width * height)
    small.getPixels(pixels, 0, width, 0, 0, width, height)
    if (small !== picture) small.recycle()
    return Bitmap.createBitmap(blurred(pixels, width, height), width, height, Bitmap.Config.ARGB_8888)
}

/** Gaussian blur of 5 % of the canvas width (44 pixels there), one direction after the other. */
private fun blurred(pixels: IntArray, width: Int, height: Int): IntArray {
    val sigma = 884 * 0.05 / 16
    val reach = 8
    val weights = DoubleArray(2 * reach + 1) { exp(-(it - reach.toDouble()) * (it - reach) / (2 * sigma * sigma)) }
    val total = weights.sum()
    fun pass(from: IntArray, across: Boolean) = IntArray(from.size) { place ->
        val x = place % width
        val y = place / width
        var red = 0.0
        var green = 0.0
        var blue = 0.0
        for (step in -reach..reach) {
            val pixel = if (across) {
                from[y * width + (x + step).coerceIn(0, width - 1)]
            } else {
                from[(y + step).coerceIn(0, height - 1) * width + x]
            }
            val weight = weights[step + reach] / total
            red += weight * (pixel shr 16 and 0xff)
            green += weight * (pixel shr 8 and 0xff)
            blue += weight * (pixel and 0xff)
        }
        (0xff shl 24) or (red.roundToInt() shl 16) or (green.roundToInt() shl 8) or blue.roundToInt()
    }
    return pass(pass(pixels, true), false)
}
