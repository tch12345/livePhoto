/// The steps of Undo and Redo, the same as ui/undo.js. It knows nothing about what a step contains.
struct UndoSteps<Step: Equatable> {
    private(set) var steps: [Step] = []
    private var at = -1
    private static var limit: Int { 100 }

    var canUndo: Bool { at > 0 }
    var canRedo: Bool { at < steps.count - 1 }

    /// Starts again, for a new video.
    mutating func reset(_ step: Step) { (steps, at) = ([step], 0) }

    mutating func clear() { (steps, at) = ([], -1) }

    /// Keeps a finished change. What was undone before it is forgotten.
    mutating func add(_ step: Step) {
        if at >= 0, steps[at] == step { return }
        steps = Array((steps.prefix(at + 1) + [step]).suffix(Self.limit + 1))
        at = steps.count - 1
    }

    mutating func undo() -> Step? {
        guard canUndo else { return nil }
        at -= 1
        return steps[at]
    }

    mutating func redo() -> Step? {
        guard canRedo else { return nil }
        at += 1
        return steps[at]
    }
}
