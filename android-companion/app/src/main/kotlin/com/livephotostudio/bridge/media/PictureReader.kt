package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.HandlerThread
import com.livephotostudio.bridge.domain.StudioVideoInfo
import com.livephotostudio.bridge.domain.uprightMatrix
import java.io.Closeable
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Reads frames of a video as upright pictures, with the same steps and colours as [EditRenderer]. */
internal object PictureReader {
    /** More than most phones can draw at once. */
    const val LARGEST_SIDE = 4096

    /**
     * Blocks, and [use] is called on the same thread with the place of the frame in [stored] (µs, rising) and its picture.
     *
     * @param mustBeComplete a missing last frame is an error
     * @param checkpoint throws when the work was cancelled
     */
    fun read(
        context: Context,
        video: StudioVideoInfo,
        stored: List<Long>,
        longSide: Int,
        mustBeComplete: Boolean,
        checkpoint: () -> Unit,
        use: (Int, Bitmap) -> Unit,
    ) {
        val callbacks = HandlerThread("studio-pictures").apply { start() }
        val open = ArrayList<Closeable>()
        fun <T : Closeable> T.kept(): T = also { open += it }
        try {
            val gl = GlContext(null).kept()
            val shrink = min(1.0, longSide.toDouble() / max(video.displayWidth, video.displayHeight))
            val divider = if (shrink <= 0.5) 2 else 1
            val source = VideoFrames(
                context, Uri.parse(video.uriString), stored.first(), stored.last(),
                width = max(1, video.displayWidth / divider),
                height = max(1, video.displayHeight / divider),
                upright = uprightMatrix(video.normalizedRotation, video.turn),
                mipmaps = gl.hasMipmaps,
                callbacks = Handler(callbacks.looper),
                storedTimes = stored,
                times = stored.indices.map { it.toDouble() },
            ).kept()
            val small = GlPicture(
                max(1, (video.displayWidth * shrink).roundToInt()),
                max(1, (video.displayHeight * shrink).roundToInt()),
            ).kept()
            val mixer = GlProgram(GlShaders.MIX).kept()
            for (place in stored.indices) {
                checkpoint()
                val decoded = source.show(place.toDouble(), blended = false).first
                small.drawInto(clear = false) {
                    mixer.use()
                    mixer.picture("first", 0, decoded.texture)
                    mixer.picture("second", 1, decoded.texture)
                    mixer.set("share", 0f)
                    mixer.set("light", 1f)
                    mixer.fill(FrameComposer.whole(small), small.width, small.height)
                }
                use(place, small.toBitmap())
            }
            if (mustBeComplete) source.finish()
        } finally {
            open.asReversed().forEach { runCatching { it.close() } }
            callbacks.quitSafely()
        }
    }
}
