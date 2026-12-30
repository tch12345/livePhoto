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
  assert.equal(I18n.t('devices.connectedName', { name: '$& {name}.mov' }), '$& {name}.mov connected');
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
  const moduleFiles = walkFiles(new URL('../modules/', dir), '.js');
  const app = [
    ...['../app.js', '../mock.js'].map((file) => new URL(file, dir)),
    ...moduleFiles,
  ].map((file) => fs.readFileSync(file, 'utf8')).join('\n');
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
  const readAll = (folder, extension) => fs.readdirSync(new URL(folder, root), { recursive: true })
    .filter((file) => file.endsWith(extension))
    .map((file) => fs.readFileSync(new URL(folder + file, root), 'utf8'))
    .join('\n');
  const swift = readAll('crates/macos-bridge/swift/', '.swift');
  const rust = readAll('src-tauri/src/', '.rs');
  const codes = [
    ...swift.matchAll(/(?:jsonError\(|code: |fallback: )"([a-z_]+)"/g),
    ...rust.matchAll(/(?:Self|CommandError)::new\(\s*"([a-z_]+)"/g),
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

function walkFiles(rootUrl, ext) {
  const results = [];
  for (const entry of fs.readdirSync(rootUrl, { withFileTypes: true })) {
    const child = new URL(entry.isDirectory() ? `${entry.name}/` : entry.name, rootUrl);
    if (entry.isDirectory()) results.push(...walkFiles(child, ext));
    else if (entry.name.endsWith(ext)) results.push(child);
  }
  return results;
}

function parseAppleStrings(source, label) {
  const entries = new Map();
  for (const match of source.matchAll(/^"([^"]+)"\s*=\s*"((?:\\.|[^"\\])*)";/gm)) {
    const [, key, val] = match;
    assert.ok(!entries.has(key), `${label} has duplicate key: ${key}`);
    assert.ok(val.trim().length > 0, `${label} has empty value for: ${key}`);
    entries.set(key, val);
  }
  return entries;
}

const printfPlaceholders = (text) => [...text.matchAll(/%(?:\d+\$)?(?:\.\d+)?[@dfsu]/g)].map((m) => m[0]).sort();

/** The texts a Swift file can ask for. Names put together from a check and its result are written out. */
function swiftKeys(source) {
  const results = ['pass', 'warn', 'fail'];
  const written = (text) => (text.includes('\\(result)') ? results.map((one) => text.replace('\\(result)', one)) : [text]);
  const made = (call) => [...source.matchAll(call)].flatMap((m) => written(m[1]));
  const words = made(/\bmake\((?:[^"()]*\? )?"([^"]+)"/g)
    .concat([...source.matchAll(/\bmake\([^\n]*/g)].flatMap((m) => [...m[0].matchAll(/"([a-z.]+)"/g)].map((one) => one[1])));
  const aspects = [...source.matchAll(/"(check\.aspect\.\w+)"/g)].map((m) => m[1]);
  const changes = made(/\bchange\("([^"]+)"/g);
  return made(/L10n\.tr\("((?:\\\(\w+\)|[^"\\])+)"/g).flatMap((key) => {
    if (key.startsWith('check.\\(key)')) return [...new Set(words)].map((word) => key.replace('\\(key)', word));
    if (key.startsWith('\\(key)')) return aspects.map((word) => key.replace('\\(key)', word));
    if (key === 'autofix.\\(id)') return changes.map((word) => key.replace('\\(id)', word));
    return [key];
  });
}

test('iOS en.lproj and zh-Hans.lproj string tables match and every L10n.tr key exists', () => {
  const root = new URL('../ios-companion/', import.meta.url);
  for (const table of ['Localizable.strings', 'InfoPlist.strings']) {
    const en = parseAppleStrings(fs.readFileSync(new URL(`Resources/en.lproj/${table}`, root), 'utf8'), `en/${table}`);
    const zh = parseAppleStrings(fs.readFileSync(new URL(`Resources/zh-Hans.lproj/${table}`, root), 'utf8'), `zh-Hans/${table}`);
    assert.ok(en.size > 0, `${table} should not be empty`);
    assert.deepEqual([...zh.keys()].sort(), [...en.keys()].sort(), `zh-Hans/${table} keys differ from en`);
    for (const [key, enVal] of en) {
      assert.doesNotMatch(enVal, /\p{Script=Han}/u, `en/${table} contains Han in ${key}`);
      assert.deepEqual(printfPlaceholders(zh.get(key)), printfPlaceholders(enVal), `${table} placeholders differ for ${key}`);
    }
  }

  const enLocalizable = parseAppleStrings(
    fs.readFileSync(new URL('Resources/en.lproj/Localizable.strings', root), 'utf8'),
    'en/Localizable.strings',
  );
  const swiftFiles = walkFiles(new URL('Sources/', root), '.swift');
  let usedKeys = 0;
  for (const fileUrl of swiftFiles) {
    const source = fs.readFileSync(fileUrl, 'utf8');
    const name = fileUrl.pathname.split('/').pop();
    for (const key of swiftKeys(source)) {
      usedKeys += 1;
      assert.ok(enLocalizable.has(key), `${name}: missing iOS L10n key "${key}"`);
    }
    if (name !== 'BridgeHTMLTemplates.swift') {
      assert.doesNotMatch(source, /"[^"]*\p{Script=Han}[^"]*"/u, `${name}: hardcoded Chinese string literal`);
    }
  }
  assert.ok(usedKeys > 80, `expected >80 L10n.tr usages in iOS Swift files, got ${usedKeys}`);
});

function parseAndroidStrings(source, label) {
  const entries = new Map();
  for (const match of source.matchAll(/<string\s+name="([^"]+)">([\s\S]*?)<\/string>/g)) {
    const [, key, val] = match;
    assert.ok(!entries.has(key), `${label} has duplicate key: ${key}`);
    assert.ok(val.trim().length > 0, `${label} has empty value for: ${key}`);
    entries.set(key, val);
  }
  return entries;
}

test('Android values/strings.xml and values-zh-rCN/strings.xml match and every R.string exists', () => {
  const root = new URL('../android-companion/app/src/main/', import.meta.url);
  const en = parseAndroidStrings(fs.readFileSync(new URL('res/values/strings.xml', root), 'utf8'), 'values/strings.xml');
  const zh = parseAndroidStrings(fs.readFileSync(new URL('res/values-zh-rCN/strings.xml', root), 'utf8'), 'values-zh-rCN/strings.xml');
  assert.ok(en.size > 100);
  assert.deepEqual([...zh.keys()].sort(), [...en.keys()].sort(), 'values-zh-rCN/strings.xml keys differ from en');
  for (const [key, enVal] of en) {
    assert.doesNotMatch(enVal, /\p{Script=Han}/u, `values/strings.xml contains Han in ${key}`);
    assert.deepEqual(printfPlaceholders(zh.get(key)), printfPlaceholders(enVal), `Android placeholders differ for ${key}`);
  }

  const ktFiles = walkFiles(new URL('kotlin/', root), '.kt');
  let usedKeys = 0;
  for (const fileUrl of ktFiles) {
    const source = fs.readFileSync(fileUrl, 'utf8');
    const name = fileUrl.pathname.split('/').pop();
    for (const match of source.matchAll(/R\.string\.([a-z0-9_]+)/g)) {
      usedKeys += 1;
      assert.ok(en.has(match[1]), `${name}: missing Android R.string.${match[1]}`);
    }
  }
  assert.ok(usedKeys > 80, `expected >80 R.string usages in Android Kotlin files, got ${usedKeys}`);
});

// Quiet by default: a screen shows one short line per thing, and the long explanation sits behind "?".
const uiText = [
  ...['index.html', 'app.js', 'mock.js', 'quiet.js', 'i18n/i18n.js'].map((f) => new URL(`../ui/${f}`, import.meta.url)),
  ...walkFiles(new URL('../ui/modules/', import.meta.url), '.js'),
].map((f) => fs.readFileSync(f, 'utf8')).join('\n');
const helpKeys = new Set([...uiText.matchAll(/data-help="([A-Za-z0-9]+\.[^"$]+)"/g)].map((m) => m[1]).filter((key) => key !== 'some.key')); // an example in quiet.js
const isTooLong = (code, text) => text.length > (code === 'zh-CN' ? 48 : 96);

test('help tips have text, and everything outside them stays short', () => {
  const { catalogs } = load();
  assert.ok(helpKeys.size >= 10, 'no help tips found');
  // Shown only after opening a section or when something went wrong.
  const onDemand = /^(problem\.|transfer\.(tips|androidTips)$|upload\.tips$)/;
  for (const [code, messages] of Object.entries(catalogs)) {
    for (const key of helpKeys) assert.ok(messages[key], `${code}: help text ${key} is missing`);
    for (const [key, message] of Object.entries(messages)) {
      if (helpKeys.has(key) || onDemand.test(key)) continue;
      for (const text of forms(message)) assert.ok(!isTooLong(code, text), `${code}: ${key} is too long to be always visible`);
    }
  }
});

test('every reason why a P2P transfer ended has a message', () => {
  const { catalogs } = load();
  const rust = fs.readFileSync(new URL('../crates/livephoto-p2p/src/lib.rs', import.meta.url), 'utf8');
  const names = [...rust.match(/pub enum Problem \{([^}]+)\}/)[1].matchAll(/^\s+([A-Z]\w+),/gm)].map((m) => m[1]);
  assert.ok(names.length >= 13);
  const read = (path) => fs.readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
  const iphone = read('ios-companion/Sources/ViewModels/AnywhereTransfer.swift');
  const android = read('android-companion/app/src/main/kotlin/com/livephotostudio/bridge/ui/BridgeViewModel.kt');
  for (const name of names) {
    const key = `problem.p2p_${name.replace(/(?<!^)([A-Z])/g, '_$1').toLowerCase()}`;
    for (const [code, messages] of Object.entries(catalogs)) assert.ok(messages[key], `${code}: missing ${key}`);
    const code = key.replace('problem.p2p_', '');
    assert.ok(iphone.includes(`"${code}": "error.p2p.${code}"`), `iPhone: missing ${code}`);
    // Android words the last one without its name.
    if (code !== 'interrupted') assert.ok(android.includes(`"${code}" -> R.string.p2p_${code}`), `Android: missing ${code}`);
  }
});

test('no text is left over that nothing shows', () => {
  const { catalogs } = load();
  // Put together from a code at run time.
  const dynamic = /^(problem|outcome|check|readiness|view|flag|verdict|iosGate|audit\.status|tools\.done)\./;
  for (const key of Object.keys(catalogs.en)) {
    assert.ok(dynamic.test(key) || uiText.includes(`'${key}'`) || uiText.includes(`"${key}"`), `${key} is not used`);
  }
});

test('the iPhone and iPad app follows the same rule', () => {
  const root = new URL('../ios-companion/', import.meta.url);
  const files = walkFiles(new URL('Sources/', root), '.swift').map((f) => fs.readFileSync(f, 'utf8'));
  const source = files.join('\n');
  const help = new Set([...source.matchAll(/(?:HelpTip\(|helpKey: |detail: )"([^"]+)"/g)].map((m) => m[1]));
  assert.ok(help.size >= 6, 'no help tips found');
  const used = new Set(files.flatMap((file) => swiftKeys(file)));
  for (const [code, lproj] of [['en', 'en'], ['zh-CN', 'zh-Hans']]) {
    const strings = parseAppleStrings(fs.readFileSync(new URL(`Resources/${lproj}.lproj/Localizable.strings`, root), 'utf8'), lproj);
    for (const key of help) assert.ok(strings.has(key), `${lproj}: help text ${key} is missing`);
    for (const [key, text] of strings) {
      assert.ok(used.has(key) || source.includes(`"${key}"`), `${key} is not used`);
      if (help.has(key) || /^(error|status)\.|A11y$|\.a11y|^transfer\.initialStatus$/.test(key)) continue;
      assert.ok(!isTooLong(code, text), `${lproj}: ${key} is too long to be always visible`);
    }
  }
});
