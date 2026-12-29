// The steps of Undo and Redo. It knows nothing about what a step contains.
(() => {
  const LIMIT = 100;

  /** `same` says whether two steps look alike, so that nothing is kept twice. */
  window.createUndo = (same) => {
    let steps = [];
    let at = -1;
    return {
      /** Starts again, for a new video. */
      reset(step) {
        steps = [step];
        at = 0;
      },
      /** Keeps a finished change. What was undone before it is forgotten. */
      add(step) {
        if (at >= 0 && same(steps[at], step)) return;
        steps = [...steps.slice(0, at + 1), step].slice(-LIMIT - 1);
        at = steps.length - 1;
      },
      undo: () => (at > 0 ? steps[at -= 1] : null),
      redo: () => (at < steps.length - 1 ? steps[at += 1] : null),
      get canUndo() { return at > 0; },
      get canRedo() { return at < steps.length - 1; },
    };
  };
})();
