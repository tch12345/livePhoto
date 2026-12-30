package com.livephotostudio.bridge.domain

import com.livephotostudio.core.PanelFraming
import com.livephotostudio.core.neededAdaptation
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Compares the turned main video with `spec/adjustments.json`, which all apps share. */
class TurnTest {

    private class Example(val turn: Turn, val size: List<Double>, val topLeft: List<Double>, val topRight: List<Double>)

    private val examples: List<Example> = run {
        val spec = generateSequence(File("").absoluteFile) { it.parentFile }
            .map { File(it, "spec/adjustments.json") }
            .first { it.isFile }
            .readText()
            .replace(Regex("\\s+"), "")
        Regex("\\{[^{}]*\\}").findAll(spec.substringAfter("\"turn\":[").substringBefore("}]") + "}").map { found ->
            val case = found.value
            fun pair(key: String) =
                Regex("\"$key\":\\[([^\\]]*)\\]").find(case)!!.groupValues[1].split(',').map { it.toDouble() }
            Example(
                Turn(
                    Regex("\"quarter_turns\":(\\d)").find(case)!!.groupValues[1].toInt(),
                    Regex("\"mirrored\":(true|false)").find(case)!!.groupValues[1] == "true",
                ),
                pair("size"), pair("top_left"), pair("top_right"),
            )
        }.toList()
    }

    /** A video that is upright at 1920 x 1080, stored with a rotation. */
    private fun video(rotation: Int = 0, width: Int = 1920, height: Int = 1080): StudioVideoInfo {
        val isSideways = rotation % 180 != 0
        return StudioVideoInfo(
            "a", "a.mp4", 5000, if (isSideways) height else width, if (isSideways) width else height, rotation, 1, fps = 30.0,
        )
    }

    /** What the shader does: a place in the picture on the screen gives the place in the stored one, from the bottom left. */
    private fun FloatArray.at(place: List<Double>) = listOf(
        this[0] * place[0] + this[4] * place[1] + this[12],
        this[1] * place[0] + this[5] * place[1] + this[13],
    )

    @Test
    fun theShaderMatrixGivesTheSharedPlaces_forEveryStoredRotation() {
        assertEquals(8, examples.size)
        assertEquals(8, examples.map { it.turn }.distinct().size)
        for (rotation in listOf(0, 90, 180, 270)) {
            // Where the file has a place of the upright picture, counted from the bottom left.
            fun inFile(x: Double, y: Double) = when (rotation) {
                90 -> listOf(y, x)
                180 -> listOf(1 - x, y)
                270 -> listOf(1 - y, 1 - x)
                else -> listOf(x, 1 - y)
            }
            for (example in examples) {
                val shown = ClipEdit(turn = example.turn).turned(video(rotation))
                val name = "${example.turn} stored at $rotation"
                assertEquals(name, example.size, listOf(shown.displayWidth.toDouble(), shown.displayHeight.toDouble()))
                val matrix = uprightMatrix(shown.normalizedRotation, shown.turn)
                for ((source, place) in listOf(inFile(0.25, 0.25) to example.topLeft, inFile(0.75, 0.25) to example.topRight)) {
                    val found = matrix.at(place)
                    assertEquals(name, source[0], found[0], 1e-6)
                    assertEquals(name, source[1], found[1], 1e-6)
                }
            }
        }
    }

    @Test
    fun aTurnedVideoKeepsItsOwnShapeAndIsEncoded() {
        for (example in examples) {
            val edit = ClipEdit(turn = example.turn)
            assertFalse(edit.usesCanvas)
            assertEquals(!example.turn.isNone, edit.isEdited)
            assertEquals(!example.turn.isNone, needsEncoding(video(), edit, keepOriginal = false, hasRepeats = false, startMs = 0L))
            assertFalse(needsEncoding(video(), edit, keepOriginal = true, hasRepeats = false, startMs = 0L))
            val written = writtenVideo(video(90), 2500L, edit, keepOriginal = false)
            assertEquals(example.size, listOf(written.displayWidth.toDouble(), written.displayHeight.toDouble()))
            assertEquals(Turn(), written.turn)
            assertEquals(1920, writtenVideo(video(90), 2500L, edit, keepOriginal = true).displayWidth)
        }
    }

    @Test
    fun theLimitsAreThoseOfTheTurnedShape() {
        val wide = video(width = 2208, height = 1242)
        assertEquals(2208, writtenVideo(wide, 2500L, ClipEdit(), false).displayWidth)
        // A tall picture may only be 1920 high.
        val tall = writtenVideo(wide, 2500L, ClipEdit(turn = Turn(1)), false)
        assertEquals(neededAdaptation(video(width = 1242, height = 2208).facts()).size?.let(::PixelSize), PixelSize(tall.displayWidth, tall.displayHeight))
        assertEquals(1920, tall.displayHeight)
    }

    @Test
    fun onlyTheMainVideoOfACollageIsTurned() {
        val edit = ClipEdit(turn = Turn(1), collageVideos = listOf(video()))
        val panel = edit.panelRects()[0]
        val (main, added) = edit.drawn(0, video()) to edit.drawn(1, video())
        assertEquals(1080.0 / 1920, main.width / main.height, 1e-9)
        assertEquals(1920.0 / 1080, added.width / added.height, 1e-9)
        assertEquals(panel.width, main.width, 1e-6)
        assertTrue(edit.usesCanvas)
    }

    @Test
    fun theButtonsTurnWhatIsOnTheScreen() {
        // Four turns are a whole round, with and without a mirror.
        for (start in listOf(Turn(), Turn(0, true), Turn(2, true))) {
            var turn = start
            repeat(4) { turn = turn.rotated() }
            assertEquals(start, turn)
        }
        // A place on the screen goes a quarter clockwise, whatever was turned before.
        for (example in examples) {
            val next = examples.first { it.turn == example.turn.rotated() }
            for ((before, after) in listOf(example.topLeft to next.topLeft, example.topRight to next.topRight)) {
                assertEquals("${example.turn}", listOf(1 - before[1], before[0]), after)
            }
            val flipped = examples.first { it.turn == example.turn.flipped() }
            assertEquals("${example.turn}", listOf(1 - example.topLeft[0], example.topLeft[1]), flipped.topLeft)
        }
    }

    @Test
    fun aTurnStartsThePositionAgain_andAWholeVideoStaysWhole() {
        val whole = ClipEdit(framing = PanelFraming(fitZoom(video())))
        val turned = whole.rotated(video())
        assertEquals(PanelFraming(fitZoom(turned.turned(video()))), turned.framing)
        assertTrue(turned.framing.zoom > whole.framing.zoom + 0.1)
        assertEquals(PanelFraming(1.5), ClipEdit(framing = PanelFraming(1.5, 0.2, -0.1)).rotated(video()).framing)
        assertFalse(ClipEdit().rotated(video()).framed)
    }

    @Test
    fun aFlipMirrorsThePosition() {
        val flipped = ClipEdit(framing = PanelFraming(1.5, 0.2, -0.1)).flipped()
        assertEquals(PanelFraming(1.5, -0.2, -0.1), flipped.framing)
        // Zero stays zero, or a flipped video would count as framed.
        assertFalse(ClipEdit().flipped().framed)
        assertEquals(ClipEdit(), ClipEdit().flipped().flipped())
        val collage = ClipEdit(collageVideos = listOf(video()), panels = List(3) { PanelFraming(1.2, 0.1) }).flipped()
        assertEquals(listOf(-0.1, 0.1, 0.1), collage.panels.map { it.offsetX })
    }

    @Test
    fun eachVideoOfACollageTurnsByItself() {
        val rest = PanelFraming(1.5, 0.2, -0.1, coverSec = 0.7)
        val edit = ClipEdit(collageVideos = List(2) { video() }, panels = List(3) { rest })
        for (panel in 0..2) {
            val rotated = edit.rotated(video(), panel)
            assertEquals(List(3) { if (it == panel) Turn(1) else Turn() }, (0..2).map(rotated::turnOf))
            // The size and the rest frame stay, the position starts again.
            val framing = rotated.framingOf(panel)
            assertEquals(listOf(1.5, 0.0, 0.0, 0.7), listOf(framing.zoom, framing.offsetX, framing.offsetY, framing.coverSec))
            val shown = rotated.shownVideos(video())
            for (index in 0..2) {
                assertEquals(index == panel, shown[index].displayWidth == video().displayHeight)
                if (index != panel) assertEquals(rest, rotated.framingOf(index))
            }
            // Turning four times or flipping twice gives the picture back, also when it is mirrored.
            val flipped = edit.flipped(panel)
            assertEquals(Turn(0, true), flipped.turnOf(panel))
            assertEquals(-0.2, flipped.framingOf(panel).offsetX, 1e-9)
            assertEquals(edit, flipped.flipped(panel))
            assertEquals(Turn(3, true), flipped.rotated(video(), panel).turnOf(panel))
            assertEquals(Turn(), (1..4).fold(edit) { one, _ -> one.rotated(video(), panel) }.turnOf(panel))
        }
    }

    @Test
    fun everyTurnIsOneStepForUndo() {
        val plan = recommendedTrimWindow(5000)
        val steps = UndoSteps<StudioStep>()
        fun step(edit: ClipEdit) = StudioStep(plan, edit, false)
        steps.reset(step(ClipEdit()))
        val once = ClipEdit().rotated(video())
        steps.add(step(once))
        steps.add(step(once.rotated(video())))
        assertEquals(once, steps.undo()?.edit)
        assertEquals(ClipEdit(), steps.undo()?.edit)
        assertEquals(once, steps.redo()?.edit)
    }
}
