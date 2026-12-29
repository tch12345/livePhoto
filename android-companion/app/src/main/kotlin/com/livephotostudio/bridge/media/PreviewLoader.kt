package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.Bitmap
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.previewPlaces
import kotlin.math.exp
import kotlin.math.max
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

    /** [stored] are the times of frames in the file, and [shown] which of them is shown when, up to the main frame. */
    fun load(
        context: Context,
        video: StudioVideoInfo,
        stored: List<Long>,
        shown: List<Pair<Int, Double>>,
        longSide: Int,
        withBackdrops: Boolean,
        checkpoint: () -> Unit,
    ): PreviewClip {
        // Pictures this small can all stay in memory, so each is decoded once, forwards, whatever the direction.
        val places = previewPlaces(shown.map { it.second }, SHORTEST_STEP).map { shown[it] }
        val needed = places.map { it.first }.distinct().sorted()
        val pictures = HashMap<Int, Bitmap>()
        val backdrops = HashMap<Int, Bitmap>()
        PictureReader.read(
            context, video, needed.map { stored[it] }, longSide, mustBeComplete = false, checkpoint = checkpoint,
        ) { place, picture ->
            pictures[needed[place]] = picture
            if (withBackdrops) backdrops[needed[place]] = blurredBackdrop(picture)
        }
        return PreviewClip(
            places.map { it.second },
            places.map { pictures.getValue(it.first) },
            if (withBackdrops) places.map { backdrops.getValue(it.first) } else emptyList(),
        )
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
