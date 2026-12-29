package com.livephotostudio.bridge.media

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import android.net.Uri
import com.livephotostudio.bridge.domain.StudioVideoInfo
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn

/** Small frames of a whole video, one after the other, for the bar below the trimmer. */
internal object Filmstrip {
    const val FRAMES = 10
    private const val LONG_SIDE = 240

    /** Emits the frames read so far. Ends early when the video cannot be decoded. */
    fun load(context: Context, video: StudioVideoInfo): Flow<List<Bitmap>> = flow {
        val step = video.durationMs * 1000L / FRAMES
        // The exact frame can take long in a long video, and nobody could see the difference there.
        val option = if (step > 2_000_000L) MediaMetadataRetriever.OPTION_CLOSEST_SYNC else MediaMetadataRetriever.OPTION_CLOSEST
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(context, Uri.parse(video.uriString))
            var frames = emptyList<Bitmap>()
            for (index in 0 until FRAMES) {
                val frame = runCatching { retriever.smallFrame(step * index + step / 2, option, LONG_SIDE) }.getOrNull()
                    ?: frames.lastOrNull() ?: break
                frames = frames + frame
                emit(frames)
            }
        } finally {
            runCatching { retriever.release() }
        }
    }.flowOn(Dispatchers.IO)
}
