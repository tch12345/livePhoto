/* Language library for LivePhoto Studio. Plain script, no build step, no dependencies.
   Load this file first, then each file in locales/, then app.js. See docs/i18n.md. */
(() => {
  'use strict';

  const FALLBACK = 'en';
  const STORAGE_KEY = 'livephoto.language';
  const ATTRIBUTES = ['title', 'aria-label', 'placeholder', 'alt'];

  const locales = new Map();
  const listeners = new Set();
  let current = FALLBACK;

  /** Adds a language. `code` is a BCP 47 tag; `name` is the language's own name. */
  function register(code, name, messages) {
    locales.set(code, { name, messages });
  }

  function readSaved() {
    try {
      return localStorage.getItem(STORAGE_KEY);
    } catch {
      return null;
    }
  }

  /** Finds a registered language: exact tag first, then same base language (zh-SG -> zh-CN). */
  function match(tag) {
    if (!tag) return null;
    const wanted = String(tag).toLowerCase();
    const codes = [...locales.keys()];
    const base = wanted.split('-')[0];
    return codes.find((c) => c.toLowerCase() === wanted)
      || codes.find((c) => c.toLowerCase().split('-')[0] === base)
      || null;
  }

  function detect() {
    const preferred = [readSaved(), ...(globalThis.navigator?.languages || [])];
    for (const tag of preferred) {
      const found = match(tag);
      if (found) return found;
    }
    return FALLBACK;
  }

  function lookup(key) {
    for (const code of [current, FALLBACK]) {
      const messages = locales.get(code)?.messages;
      if (messages && Object.hasOwn(messages, key)) return { code, message: messages[key] };
    }
    return null;
  }

  function has(key) {
    return lookup(key) !== null;
  }

  /** Translates a key. Plural messages are objects such as { one, other }, chosen by params.count.
      The result is plain text: escape it before putting it into innerHTML. */
  function t(key, params = {}) {
    const found = lookup(key);
    if (!found) {
      console.warn(`[i18n] missing key: ${key}`);
      return key;
    }
    let { message } = found;
    if (typeof message === 'object') {
      const form = new Intl.PluralRules(found.code).select(Number(params.count));
      message = message[form] ?? message.other;
    }
    return message.replace(/\{(\w+)\}/g, (whole, name) =>
      (Object.hasOwn(params, name) ? String(params[name]) : whole));
  }

  /** Fills every element marked data-i18n, data-i18n-title, data-i18n-aria-label, and so on. */
  function apply(root = document) {
    root.querySelectorAll('[data-i18n]').forEach((el) => {
      el.textContent = t(el.getAttribute('data-i18n'));
    });
    for (const attr of ATTRIBUTES) {
      root.querySelectorAll(`[data-i18n-${attr}]`).forEach((el) => {
        el.setAttribute(attr, t(el.getAttribute(`data-i18n-${attr}`)));
      });
    }
  }

  function activate(code) {
    current = code;
    if (globalThis.document) {
      document.documentElement.lang = code;
      apply();
    }
    listeners.forEach((fn) => fn(code));
  }

  /** Call once after all locales are loaded. */
  function init() {
    activate(detect());
    return current;
  }

  /** Switches language and remembers the choice. Returns false if it is not registered. */
  function setLanguage(tag) {
    const code = match(tag);
    if (!code) return false;
    try {
      localStorage.setItem(STORAGE_KEY, code);
    } catch {
      // Storage unavailable: the switch still applies to this session.
    }
    activate(code);
    return true;
  }

  /** Runs fn after each language change; returns a function that stops it. */
  function onChange(fn) {
    listeners.add(fn);
    return () => listeners.delete(fn);
  }

  function languages() {
    return [...locales].map(([code, { name }]) => ({ code, name }));
  }

  function formatDate(date, options) {
    return new Intl.DateTimeFormat(current, options).format(date);
  }

  /** Translates the wallpaper report from Rust using its check ids and statuses.
      Rust stays the only place that decides pass/warn/fail; unknown checks show their id. */
  function describeReadiness(readiness, metadata, clip) {
    const outputFps = Number(readiness.output_fps ?? metadata.fps);
    const offsetSec = clip.keyframeSec - clip.startSec;
    const params = {
      duration: Number(clip.durationSec).toFixed(2),
      fps: outputFps.toFixed(1),
      sourceFps: Number(metadata.fps).toFixed(1),
      codec: String(metadata.codec).toUpperCase(),
      source: `${metadata.width}×${metadata.height}`,
      size: `${readiness.output_width}×${readiness.output_height}`,
      offset: offsetSec.toFixed(2),
      preFrames: Math.max(0, Math.round(offsetSec * outputFps)),
    };
    const checks = readiness.checks.map((check) => {
      const key = `check.${check.id}.${check.status}`;
      if (!has(`${key}.label`)) return { ...check, label: check.id, detail: '' };
      const toStandardColor = ['resize', 'autofix', 'lighter'].includes(check.id) && metadata.is_hdr;
      const highFps = check.id === 'fps' && check.status === 'warn' && outputFps > 60.5;
      const detailSuffix = toStandardColor ? 'detailHdr' : highFps ? 'detailHigh' : 'detail';
      return { ...check, label: t(`${key}.label`), detail: t(`${key}.${detailSuffix}`, params) };
    });
    let summary = 'readiness.notReady';
    if (readiness.ready) {
      summary = checks.every((c) => c.id === 'aspect' || c.status === 'pass') ? 'readiness.perfect' : 'readiness.ready';
      // An adjusted clip is encoded, so it must not promise the original quality.
      if (summary === 'readiness.perfect' && checks.some((c) => c.id === 'edit')) summary = 'readiness.edited';
      if (summary === 'readiness.perfect' && checks.some((c) => c.id === 'resize')) summary = 'readiness.resized';
      if (summary === 'readiness.perfect' && checks.some((c) => c.id === 'autofix')) summary = 'readiness.autofixed';
      if (summary === 'readiness.perfect' && checks.some((c) => c.id === 'lighter')) summary = 'readiness.lighter';
    } else if (checks.some((c) => c.id === 'size' && c.status === 'fail')) {
      summary = 'readiness.tooLarge';
    } else if (checks.some((c) => c.id === 'bitrate' && c.status === 'fail')) {
      summary = 'readiness.tooHeavy';
    } else if (checks.some((c) => c.id === 'keyframe' && c.status === 'fail')) {
      summary = 'readiness.coverOutside';
    } else if (checks.some((c) => c.id === 'leadin' && c.status === 'fail')) {
      summary = 'readiness.leadinTooShort';
    } else if (checks.some((c) => c.id === 'duration' && c.status === 'pass')) {
      // With a good length, only a low frame rate can take a clip below "ready".
      summary = 'readiness.lowFps';
    } else if (readiness.recommended_duration_sec <= clip.durationSec + 0.05
      && metadata.duration_sec <= clip.durationSec + 0.05) {
      // The whole video is already used, so there is nothing to lengthen.
      summary = 'readiness.tooShort';
    }
    // Only the size and the data rate are known to stop the motion. The other problems may.
    const warning = readiness.ready ? null
      : t(['readiness.tooLarge', 'readiness.tooHeavy'].includes(summary) ? 'wallpaper.wontMove' : 'wallpaper.mayNotMove');
    return { ...readiness, summary: t(summary), warning, checks };
  }

  globalThis.I18n = {
    register, init, t, has, apply, setLanguage, onChange, languages, formatDate, describeReadiness,
    get language() { return current; },
  };
})();
