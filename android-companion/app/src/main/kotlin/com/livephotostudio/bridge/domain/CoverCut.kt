package com.livephotostudio.bridge.domain

import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** How a picture becomes a cover: made smaller to [scaled], then this part of it. */
data class CoverCut(val scaled: PixelSize, val x: Int, val y: Int, val width: Int, val height: Int) {
    companion object {
        /** As large as the photos of a phone, so a huge picture does not fill the memory. */
        const val LONGEST_SIDE = 4032

        /** The largest part in the shape of the video, from the centre. Never enlarged. */
        fun of(picture: PixelSize, video: PixelSize, longestSide: Int = LONGEST_SIDE): CoverCut {
            val shape = video.width.toDouble() / video.height
            val cutWidth = min(picture.width.toDouble(), picture.height * shape)
            val cutHeight = min(picture.height.toDouble(), picture.width / shape)
            val scale = min(1.0, longestSide / max(cutWidth, cutHeight))
            val scaled = PixelSize(max(1, (picture.width * scale).roundToInt()), max(1, (picture.height * scale).roundToInt()))
            val width = (cutWidth * scale).roundToInt().coerceIn(1, scaled.width)
            val height = (cutHeight * scale).roundToInt().coerceIn(1, scaled.height)
            return CoverCut(scaled, (scaled.width - width) / 2, (scaled.height - height) / 2, width, height)
        }
    }
}
