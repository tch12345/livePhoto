// Run with: node --test tests/wallpaper-rules.test.mjs
// The demo data must follow the same Lock Screen rules as the real app.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const read = (path) => fs.readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const { cases } = JSON.parse(read('spec/wallpaper-rules.json'));
const window = {};
vm.runInNewContext(read('ui/mock.js'), { window, setTimeout, console });
const backend = window.createMockBackend({});

for (const item of cases) {
  test(`ui/mock.js: ${item.name}`, async () => {
    const evaluate = (keepOriginal) => backend('evaluate_wallpaper', {
      metadata: { width: item.width, height: item.height, fps: item.fps, duration_sec: 10, file_size_bytes: (item.mbps ?? 0) * 1e6 / 8 * 10, is_passthrough_compatible: true },
      startSec: 0, durationSec: item.duration_sec, keyframeSec: item.keyframe_sec, edited: false, keepOriginal,
    });
    const report = await evaluate(true);
    const notPassed = Object.fromEntries(report.checks
      .filter((check) => check.status !== 'pass' && check.id !== 'aspect').map((check) => [check.id, check.status]));
    assert.deepEqual(notPassed, item.not_passed);
    assert.deepEqual([report.score, report.ready], [item.score, item.ready]);
    const fixed = await evaluate(false);
    assert.deepEqual([fixed.output_width, fixed.output_height], item.resized ?? [item.width, item.height]);
    assert.equal(fixed.output_fps, item.adjusted_fps ?? item.fps);
    assert.ok(!fixed.checks.some((check) => ['size', 'bitrate'].includes(check.id) && check.status === 'fail'));
  });
}
