package com.livephotostudio.bridge.ui.components

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.group
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

private fun PathBuilder.circle(x: Float, y: Float, radius: Float) {
    moveTo(x - radius, y)
    arcToRelative(radius, radius, 0f, true, true, radius * 2, 0f)
    arcToRelative(radius, radius, 0f, true, true, -radius * 2, 0f)
    close()
}

private fun arrowInCircle(name: String, turn: Float): ImageVector = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
    group(rotate = turn, pivotX = 12f, pivotY = 12f) {
        path(fill = SolidColor(Color.Black), pathFillType = PathFillType.EvenOdd) {
            circle(12f, 12f, 10f)
            moveTo(11f, 17f); lineTo(13f, 17f); lineTo(13f, 10.8f); lineTo(15.6f, 13.4f); lineTo(17f, 12f)
            lineTo(12f, 7f); lineTo(7f, 12f); lineTo(8.4f, 13.4f); lineTo(11f, 10.8f); close()
        }
    }
}.build()

/** Send and receive: an arrow cut out of a full circle. Material only has the outlined one. */
val SendIcon: ImageVector by lazy { arrowInCircle("Send", 0f) }
val ReceiveIcon: ImageVector by lazy { arrowInCircle("Receive", 180f) }

/** Two rings inside a ring of dots: the sign for a moving photo in every app of this project. */
val MovingPhotoIcon: ImageVector by lazy {
    val ink = SolidColor(Color.Black)
    ImageVector.Builder("MovingPhoto", 24.dp, 24.dp, 24f, 24f).apply {
        path(stroke = ink, strokeLineWidth = 1.7f) { circle(12f, 12f, 3.3f) }
        path(stroke = ink, strokeLineWidth = 1.05f) { circle(12f, 12f, 7.6f) }
        path(fill = ink) {
            for (step in 0 until 36) {
                val angle = 2 * PI * step / 36
                circle(12f + 10.9f * cos(angle).toFloat(), 12f + 10.9f * sin(angle).toFloat(), 0.5f)
            }
        }
    }.build()
}
