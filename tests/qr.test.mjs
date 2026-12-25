// Run with: node --test tests/qr.test.mjs
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const qrSource = fs.readFileSync(new URL('../ui/qr.js', import.meta.url), 'utf8');
const context = vm.createContext({ TextEncoder, Uint8Array });
vm.runInContext(qrSource, context);
const { QrCode } = context;

test('generates valid QR matrices with finder, timing, and dark module patterns', () => {
  const url = 'http://192.168.1.42:54321/0123456789abcdef0123456789abcdef/';
  const { size, modules } = QrCode.makeMatrix(url);
  // 61 bytes at ECC M fits in Version 4 (33x33)
  assert.equal(size, 33);
  assert.equal(modules.length, 33);

  // Top-left 7x7 finder pattern outer ring and 3x3 center
  for (let i = 0; i < 7; i += 1) {
    assert.equal(modules[0][i], 1);
    assert.equal(modules[6][i], 1);
    assert.equal(modules[i][0], 1);
    assert.equal(modules[i][6], 1);
  }
  assert.equal(modules[3][3], 1);
  assert.equal(modules[1][1], 0);

  // Dark module at (4*version + 9, 8) = (size - 8, 8)
  assert.equal(modules[size - 8][8], 1);

  // Timing patterns along row 6 and col 6
  for (let i = 8; i < size - 8; i += 1) {
    assert.equal(modules[6][i], i % 2 === 0 ? 1 : 0);
    assert.equal(modules[i][6], i % 2 === 0 ? 1 : 0);
  }
});

test('renders crisp CSP-safe inline SVG with quiet zone', () => {
  const svg = QrCode.toSvg('http://192.168.1.24:54321/token/');
  assert.match(svg, /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" viewBox="0 0 \d+ \d+"/);
  assert.match(svg, /fill="#ffffff"/);
  assert.match(svg, /fill="#000000"/);
  assert.doesNotMatch(svg, /<script/i);
});
