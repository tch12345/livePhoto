// Run with: node --test tests/undo.test.mjs
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

function steps() {
  const context = vm.createContext({ window: {} });
  vm.runInContext(fs.readFileSync(new URL('../ui/undo.js', import.meta.url), 'utf8'), context);
  return context.window.createUndo((a, b) => a === b);
}

test('goes back and forward, and a new change forgets what was undone', () => {
  const undo = steps();
  assert.equal(undo.undo(), null);
  undo.reset('a');
  undo.add('b');
  undo.add('b'); // nothing changed
  undo.add('c');
  assert.equal(undo.undo(), 'b');
  assert.equal(undo.undo(), 'a');
  assert.equal(undo.undo(), null);
  assert.equal(undo.canUndo, false);
  assert.equal(undo.redo(), 'b');
  undo.add('d');
  assert.equal(undo.canRedo, false);
  assert.equal(undo.redo(), null);
  assert.equal(undo.undo(), 'b');
});

test('a new video starts without steps, and very old steps are dropped', () => {
  const undo = steps();
  undo.reset(0);
  for (let step = 1; step <= 150; step += 1) undo.add(step);
  let last = null;
  for (let step = undo.undo(); step !== null; step = undo.undo()) last = step;
  assert.equal(last, 50);
  undo.reset('new');
  assert.equal(undo.canUndo, false);
});
