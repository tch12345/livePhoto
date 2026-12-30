package com.livephotostudio.bridge.domain

import com.livephotostudio.core.PanelFraming
import kotlin.math.abs

/**
 * How a video is turned before everything else: first clockwise, then mirrored left to right.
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

/** How a video is turned, the main one first. An added video keeps its turn in its panel. */
fun ClipEdit.turnOf(panel: Int): Turn =
    if (panel == 0) turn else panels[panel].let { Turn(it.quarterTurns.toInt() % 4, it.mirrored) }

/** A video as it is shown and written. Its sides are swapped after a quarter turn. */
fun ClipEdit.turned(video: StudioVideoInfo, panel: Int = 0): StudioVideoInfo =
    turnOf(panel).let { if (video.turn == it) video else video.copy(turn = it) }

/** Every video as it is shown and written, the main one first. */
fun ClipEdit.shownVideos(main: StudioVideoInfo): List<StudioVideoInfo> =
    (listOf(main) + collageVideos).mapIndexed { panel, video -> turned(video, panel) }

/** Turns a [video] clockwise. Its position starts again, and a whole video stays whole. */
fun ClipEdit.rotated(video: StudioVideoInfo, panel: Int = 0): ClipEdit {
    val old = framingOf(panel)
    val next = withTurn(panel, turnOf(panel).rotated())
    val isWhole = !isCollage && old.zoom != 1.0 && abs(old.zoom - fitZoom(turned(video))) < 0.01
    val zoom = if (isWhole) fitZoom(next.turned(video)) else old.zoom
    return next.withFraming(panel, next.framingOf(panel).copy(zoom = zoom, offsetX = 0.0, offsetY = 0.0))
}

/** Mirrors a video and its position left to right. */
fun ClipEdit.flipped(panel: Int = 0): ClipEdit {
    val next = withTurn(panel, turnOf(panel).flipped())
    val framing = next.framingOf(panel)
    // Not a minus sign: -0.0 is not equal to 0.0 and would count as a changed position.
    return next.withFraming(panel, framing.copy(offsetX = 0.0 - framing.offsetX))
}

/** The size and position of a panel, or of a single video. */
fun ClipEdit.withFraming(panel: Int, framing: PanelFraming): ClipEdit =
    if (isCollage) copy(panels = panels.mapIndexed { index, one -> if (index == panel) framing else one }) else copy(framing = framing)

private fun ClipEdit.withTurn(panel: Int, turn: Turn): ClipEdit = if (panel == 0) {
    copy(turn = turn)
} else {
    withFraming(panel, panels[panel].copy(quarterTurns = turn.quarters.toUByte(), mirrored = turn.mirrored))
}
