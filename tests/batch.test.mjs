// Run with: node --test tests/batch.test.mjs
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

function queue(answers = {}) {
  const context = vm.createContext({ window: {}, console: { error() {} } });
  vm.runInContext(fs.readFileSync(new URL('../ui/batch.js', import.meta.url), 'utf8'), context);
  const requests = [];
  const made = context.window.createBatchQueue({
    invoke: async (command, args) => {
      if (command === 'convert_video') {
        requests.push(args.request);
        if (args.request.video_path.includes('broken')) throw new Error('unreadable');
        return { history_record: { source_path: args.request.video_path } };
      }
      if (command === 'probe_video') return { starting_settle: 0 };
      if (command === 'analyze_clip_motion') return answers.motion ?? null;
      return { data_url: 'data:,' };
    },
    startingClip: () => ({ start: 0, duration: 2.5, keyframe: 1.88, lossless: true }),
    repairHelps: (motion) => Boolean(motion?.repair),
    describeError: (err) => err.message,
    onChange() {},
    onConverted: answers.onConverted ?? (() => {}),
  });
  return { made, requests };
}

test('a broken video does not stop the others and can be tried again', async () => {
  const { made, requests } = queue();
  await made.add(['/a.mov', '/broken.mov', '/c.mov', '/a.mov']);
  assert.equal(made.items.length, 3);
  await made.run({ mute: true, keepInfo: false });
  assert.deepEqual([...made.items].map((item) => item.state), ['done', 'failed', 'done']);
  assert.equal(made.items[1].error, 'unreadable');
  assert.ok(requests.every((request) => request.mute && !request.keep_info && request.lossless_passthrough));
  made.retry(made.items[1].id);
  assert.equal(made.count('waiting'), 1);
  await made.run({ mute: false, keepInfo: true });
  assert.equal(requests.length, 4);
  made.clear();
  assert.equal(made.items.length, 0);
});

test('stops after the video it is working on', async () => {
  const { made } = queue({ onConverted: () => made.stop() });
  await made.add(['/a.mov', '/b.mov']);
  await made.run({ mute: false, keepInfo: true });
  assert.deepEqual([...made.items].map((item) => item.state), ['done', 'waiting']);
  assert.equal(made.running, false);
});

test('leaves repeated frames out when that helps', async () => {
  const { made, requests } = queue({ motion: { repair: true } });
  await made.add(['/a.mov']);
  await made.run({ mute: false, keepInfo: true });
  assert.equal(requests[0].lossless_passthrough, false);
});
