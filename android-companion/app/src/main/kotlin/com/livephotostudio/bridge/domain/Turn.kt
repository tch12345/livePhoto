package com.livephotostudio.bridge.domain

import com.livephotostudio.core.PanelFraming
import kotlin.math.abs

/**
 * How the main video is turned before everything else: first clockwise, then mirrored left to right.
 * `TurnTest` compares it with `spec/adjustments.json`.
 */
data class Turn(
    /** Clockwise, 0 to 3. */
    val quarters: Int = 0,
    val mirrored: Boolean = false,
) {
    val isNone: Boolean get() = this == Turn()
    val swapsSides: Boolean get() = quarters % 2 == 1

    /** Turns what is on the screen once more, so a mirrored video has to turn the other way underneath. */
    fun rotated() = copy(quarters = (quarters + if (mirrored) 3 else 1) % 4)

    fun flipped() = copy(mirrored = !mirrored)

    /**
     * How one coordinate of a place in the unturned picture is made from the place in the turned one.
     * [row] says the same for the unturned picture: the factors of x, y and 1.
     */
    fun undoneIn(row: FloatArray): FloatArray {
        var (x, y, one) = row
        repeat(quarters) {
            // A quarter turn back moves (x, y) to (y, 1 - x).
            val oldX = x
            x = -y
            one += y
            y = oldX
        }
        return if (mirrored) floatArrayOf(-x, y, one + x) else floatArrayOf(x, y, one)
    }
}

/** The main video as it is shown and written. Its sides are swapped after a quarter turn. */
fun ClipEdit.turned(video: StudioVideoInfo): StudioVideoInfo = if (video.turn == turn) video else video.copy(turn = turn)

/** Turns the main video clockwise. Its position starts again, and a whole video stays whole. */
fun ClipEdit.rotated(video: StudioVideoInfo): ClipEdit {
    val next = copy(turn = turn.rotated())
    val zoom = framingOf(0).zoom
    val isWhole = !isCollage && zoom != 1.0 && abs(zoom - fitZoom(turned(video))) < 0.01
    return next.withMainFraming(PanelFraming(if (isWhole) fitZoom(next.turned(video)) else zoom))
}

/** Mirrors the main video and its position left to right. */
fun ClipEdit.flipped(): ClipEdit {
    val old = framingOf(0)
    // Not a minus sign: -0.0 is not equal to 0.0 and would count as a changed position.
    return copy(turn = turn.flipped()).withMainFraming(old.copy(offsetX = 0.0 - old.offsetX))
}

private fun ClipEdit.withMainFraming(framing: PanelFraming): ClipEdit =
    if (isCollage) copy(panels = listOf(framing) + panels.drop(1)) else copy(framing = framing)
