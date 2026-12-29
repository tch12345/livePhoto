package com.livephotostudio.bridge.domain

/** The steps of Undo and Redo, as in `ui/undo.js`. It knows nothing about what a step contains. */
class UndoSteps<T : Any> {
    private var steps: List<T> = emptyList()
    private var at = -1

    val canUndo: Boolean get() = at > 0
    val canRedo: Boolean get() = at < steps.lastIndex

    /** Starts again, for a new video. Without a step there is nothing to go back to. */
    fun reset(step: T? = null) {
        steps = listOfNotNull(step)
        at = steps.lastIndex
    }

    /** Keeps a finished change. What was undone before it is forgotten. */
    fun add(step: T) {
        if (at >= 0 && steps[at] == step) return
        steps = (steps.take(at + 1) + step).takeLast(LIMIT + 1)
        at = steps.lastIndex
    }

    fun undo(): T? = if (canUndo) steps[--at] else null
    fun redo(): T? = if (canRedo) steps[++at] else null

    private companion object {
        const val LIMIT = 100
    }
}

/** What one step of the Studio holds. */
data class StudioStep(val plan: StudioTrimPlan, val edit: ClipEdit, val keepOriginal: Boolean)
