// Run with: node --test tests/i18n.test.mjs
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const dir = new URL('../ui/i18n/', import.meta.url);
const files = fs.readdirSync(new URL('locales/', dir)).filter((f) => f.endsWith('.js'));

function load({ languages = ['en'], saved = null } = {}) {
  const catalogs = {};
  const store = new Map(saved ? [['livephoto.language', saved]] : []);
  const warnings = [];
  const context = vm.createContext({
    navigator: { languages },
    localStorage: { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, v) },
    console: { warn: (m) => warnings.push(m) },
  });
  vm.runInContext(fs.readFileSync(new URL('i18n.js', dir), 'utf8'), context);
  const { register } = context.I18n;
  context.I18n.register = (code, name, messages) => {
    catalogs[code] = messages;
    register(code, name, messages);
  };
  for (const file of files) {
    vm.runInContext(fs.readFileSync(new URL(`locales/${file}`, dir), 'utf8'), context);
  }
  context.I18n.init();
  return { I18n: context.I18n, catalogs, store, warnings };
}

const forms = (message) => (typeof message === 'object' ? Object.values(message) : [message]);
const groups = (messages) => Object.fromEntries(Object.keys(messages).map((k) => [k.split('.')[0], true]));
const placeholders = (text) => [...new Set(text.match(/\{\w+\}/g) || [])].sort();

test('every language has the same keys, placeholders and no empty text', () => {
  const { catalogs } = load();
  const keys = Object.keys(catalogs.en).sort();
  for (const [code, messages] of Object.entries(catalogs)) {
    assert.deepEqual(Object.keys(messages).sort(), keys, `${code}: keys differ from en`);
    for (const key of keys) {
      const expected = placeholders(forms(catalogs.en[key]).at(-1));
      if (typeof messages[key] === 'object') assert.ok(messages[key].other, `${code}: ${key} needs "other"`);
      for (const text of forms(messages[key])) {
        assert.ok(text.trim(), `${code}: ${key} is empty`);
        assert.deepEqual(placeholders(text), expected, `${code}: ${key} placeholders differ`);
      }
    }
  }
});

test('each locale file defines a key only once', () => {
  for (const file of files) {
    const source = fs.readFileSync(new URL(`locales/${file}`, dir), 'utf8');
    const keys = [...source.matchAll(/^ {2}'([^']+)':/gm)].map((m) => m[1]);
    assert.equal(new Set(keys).size, keys.length, `${file} has a duplicate key`);
  }
});

test('English has no Chinese text left in it', () => {
  const { catalogs } = load();
  for (const [key, message] of Object.entries(catalogs.en)) {
    assert.doesNotMatch(forms(message).join(' '), /\p{Script=Han}/u, key);
  }
});

test('picks the saved language, then the system language, then English', () => {
  assert.equal(load({ languages: ['zh-SG', 'en'] }).I18n.language, 'zh-CN');
  assert.equal(load({ languages: ['zh-CN'], saved: 'en' }).I18n.language, 'en');
  assert.equal(load({ languages: ['xx'] }).I18n.language, 'en');
});

test('switches, remembers, notifies, and rejects unknown languages', () => {
  const { I18n, store } = load();
  const seen = [];
  const stop = I18n.onChange((code) => seen.push(code));
  assert.equal(I18n.setLanguage('zh-CN'), true);
  assert.equal(I18n.t('convert.button'), '生成实况照片');
  assert.equal(store.get('livephoto.language'), 'zh-CN');
  assert.equal(I18n.setLanguage('xx'), false);
  stop();
  I18n.setLanguage('en');
  assert.deepEqual(seen, ['zh-CN']);
});

test('fills values, plurals and missing keys safely', () => {
  const { I18n, warnings } = load();
  assert.equal(I18n.t('devices.connectedCount', { count: 1 }), '1 iPhone connected');
  assert.equal(I18n.t('devices.connectedCount', { count: 2 }), '2 iPhones connected');
  assert.equal(I18n.t('toast.loaded', { name: '$& {name}.mov' }), 'Loaded $& {name}.mov');
  assert.equal(I18n.t('no.such.key'), 'no.such.key');
  assert.equal(warnings.length, 1);
});

test('a new language falls back to English for missing keys', () => {
  const { I18n } = load();
  I18n.register('ms', 'Bahasa Melayu', { 'library.delete': 'Padam' });
  I18n.setLanguage('ms');
  assert.equal(I18n.t('library.delete'), 'Padam');
  assert.equal(I18n.t('convert.button'), 'Create Live Photo');
});

test('translates the wallpaper report and names unknown checks', () => {
  const { I18n } = load();
  const report = I18n.describeReadiness(
    { ready: true, score: 90, checks: [
      { id: 'codec', status: 'warn' },
      { id: 'future', status: 'pass' },
    ] },
    { fps: 30, codec: 'vp09' },
    { startSec: 0.5, durationSec: 2.5, keyframeSec: 2.2 },
  );
  assert.equal(report.checks[0].label, 'Re-encoding');
  assert.match(report.checks[0].detail, /^VP09 /);
  assert.equal(report.checks[1].label, 'future');
  assert.equal(report.summary, I18n.t('readiness.ready'));
});

test('every key the app uses exists, and no UI text bypasses the library', () => {
  const { catalogs } = load();
  const html = fs.readFileSync(new URL('../index.html', dir), 'utf8');
  const app = fs.readFileSync(new URL('../app.js', dir), 'utf8');
  const used = [
    ...[...html.matchAll(/data-i18n(?:-[a-z-]+)?="([^"]+)"/g)].map((m) => m[1]),
    ...[...app.matchAll(/'([a-z]+\.[A-Za-z_]+)'/g)].map((m) => m[1]).filter((k) => k.split('.')[0] in groups(catalogs.en)),
  ];
  assert.ok(used.length > 100);
  for (const key of used) assert.ok(key in catalogs.en, `missing key: ${key}`);
  assert.doesNotMatch(html + app, /\p{Script=Han}/u);
});

test('every error code from Rust and Swift has a message', () => {
  const { catalogs } = load();
  const root = new URL('../../', dir);
  const swift = fs.readFileSync(new URL('crates/macos-bridge/swift/LivePhotoBridge.swift', root), 'utf8');
  const rust = fs.readFileSync(new URL('src-tauri/src/error.rs', root), 'utf8');
  const codes = [
    ...swift.matchAll(/(?:jsonError\(|code: |fallback: )"([a-z_]+)"/g),
    ...rust.matchAll(/Self::new\("([a-z_]+)"/g),
  ].map((m) => m[1]);
  assert.ok(codes.length > 20);
  for (const code of codes) assert.ok(`problem.${code}` in catalogs.en, `missing problem.${code}`);
});

test('an adjusted clip never promises original quality', () => {
  const { I18n } = load();
  const metadata = { fps: 23.976, codec: 'h264', width: 1920, height: 1080 };
  const clip = { durationSec: 2.5, keyframeSec: 1.8, startSec: 0 };
  const report = (id) => I18n.describeReadiness(
    { ready: true, output_width: 884, output_height: 1920, output_fps: 30, checks: [{ id, status: 'pass' }] }, metadata, clip);
  assert.match(report('codec').summary, /original quality/);
  assert.doesNotMatch(report('edit').summary, /original quality/);
  assert.doesNotMatch(report('resize').summary, /original quality/);
  assert.doesNotMatch(report('autofix').summary, /original quality/);
  assert.match(report('autofix').checks[0].detail, /24\.0 fps → 30\.0 fps/);
  assert.match(report('resize').checks[0].detail, /^1920×1080 becomes 884×1920/);
  metadata.is_hdr = true;
  assert.match(report('resize').checks[0].detail, /HDR becomes standard color/);
  assert.match(report('autofix').checks[0].detail, /HDR becomes standard color/);
});

test('a clip that is not ready always comes with a wallpaper warning', () => {
  const { I18n } = load();
  const metadata = { fps: 30, codec: 'h264', width: 2160, height: 3840 };
  const clip = { durationSec: 2.5, keyframeSec: 1.8, startSec: 0 };
  const report = (id, ready = false) => I18n.describeReadiness(
    { ready, output_width: 2160, output_height: 3840, checks: [{ id, status: ready ? 'pass' : 'fail' }] }, metadata, clip);
  assert.equal(report('duration', true).warning, null);
  assert.equal(report('size').warning, I18n.t('wallpaper.wontMove'));
  assert.equal(report('duration').warning, I18n.t('wallpaper.mayNotMove'));
  assert.equal(report('duration').summary, I18n.t('readiness.notReady'));
  assert.equal(report('keyframe').summary, I18n.t('readiness.coverOutside'));
  const slow = I18n.describeReadiness({ ready: false, checks: [{ id: 'duration', status: 'pass' }, { id: 'fps', status: 'warn' }] }, metadata, clip);
  assert.equal(slow.summary, I18n.t('readiness.lowFps'));
  const short = I18n.describeReadiness({ ready: false, recommended_duration_sec: 0.8, checks: [{ id: 'duration', status: 'fail' }] },
    { ...metadata, duration_sec: 0.8 }, { durationSec: 0.8, keyframeSec: 0.6, startSec: 0 });
  assert.equal(short.summary, I18n.t('readiness.tooShort'));
});
