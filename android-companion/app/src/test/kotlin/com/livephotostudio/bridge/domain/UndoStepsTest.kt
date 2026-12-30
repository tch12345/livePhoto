package com.livephotostudio.bridge.domain

import com.livephotostudio.core.Playback
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

/** The same cases as `tests/undo.test.mjs`. */
class UndoStepsTest {
    @Test
    fun goesBackAndForward_andANewChangeForgetsWhatWasUndone() {
        val steps = UndoSteps<String>()
        assertNull(steps.undo())
        steps.reset("a")
        steps.add("b")
        steps.add("b") // nothing changed
        steps.add("c")
        assertEquals("b", steps.undo())
        assertEquals("a", steps.undo())
        assertNull(steps.undo())
        assertFalse(steps.canUndo)
        assertEquals("b", steps.redo())
        steps.add("d")
        assertFalse(steps.canRedo)
        assertNull(steps.redo())
        assertEquals("b", steps.undo())
    }

    @Test
    fun aNewVideoStartsWithoutSteps_andVeryOldStepsAreDropped() {
        val steps = UndoSteps<Int>()
        steps.reset(0)
        for (step in 1..150) steps.add(step)
        assertEquals(50, generateSequence { steps.undo() }.last())
        steps.reset(-1)
        assertFalse(steps.canUndo)
        steps.reset()
        assertFalse(steps.canUndo || steps.canRedo)
    }

    @Test
    fun equalChoicesOfTheStudioAreOneStep() {
        val plan = StudioTrimPlan(5000, 0, 2500, 1900)
        val steps = UndoSteps<StudioStep>()
        steps.reset(StudioStep(plan, ClipEdit(), false))
        steps.add(StudioStep(plan.copy(), ClipEdit(), false))
        assertFalse(steps.canUndo)
        steps.add(StudioStep(plan, ClipEdit(playback = Playback.REVERSE), false))
        steps.add(StudioStep(plan, ClipEdit(playback = Playback.REVERSE), true))
        assertEquals(Playback.REVERSE, steps.undo()!!.edit.playback)
        assertEquals(Playback.FORWARD, steps.undo()!!.edit.playback)
    }
}
