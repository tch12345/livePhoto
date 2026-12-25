/* ==========================================================================
   LivePhoto Studio — Minimal ISO/IEC 18004 QR Code Generator (Byte Mode, ECC M)
   Pure JS, zero dependencies, CSP-safe SVG output. Supports Versions 1–10.
   ========================================================================== */

(function () {
  'use strict';

  // GF(256) tables with primitive polynomial x^8 + x^4 + x^3 + x^2 + 1 (0x11d)
  const EXP = new Uint8Array(512);
  const LOG = new Uint8Array(256);
  {
    let x = 1;
    for (let i = 0; i < 255; i += 1) {
      EXP[i] = x;
      LOG[x] = i;
      x <<= 1;
      if (x & 0x100) x ^= 0x11d;
    }
    for (let i = 255; i < 512; i += 1) EXP[i] = EXP[i - 255];
  }

  function gfMul(a, b) {
    return a === 0 || b === 0 ? 0 : EXP[LOG[a] + LOG[b]];
  }

  function rsGenerator(degree) {
    let poly = [1];
    for (let i = 0; i < degree; i += 1) {
      const next = new Array(poly.length + 1).fill(0);
      const factor = EXP[i];
      for (let j = 0; j < poly.length; j += 1) {
        next[j] ^= poly[j];
        next[j + 1] ^= gfMul(poly[j], factor);
      }
      poly = next;
    }
    return poly;
  }

  function rsRemainder(data, ecLen) {
    const gen = rsGenerator(ecLen);
    const rem = new Uint8Array(ecLen);
    for (let i = 0; i < data.length; i += 1) {
      const factor = data[i] ^ rem[0];
      rem.copyWithin(0, 1);
      rem[ecLen - 1] = 0;
      if (factor !== 0) {
        for (let j = 0; j < ecLen; j += 1) {
          rem[j] ^= gfMul(gen[j + 1], factor);
        }
      }
    }
    return rem;
  }

  // Version 1–10 Error Correction Level M parameters:
  // [version, totalDataBytes, ecBytesPerBlock, [group1Count, group1Data], [group2Count, group2Data], alignCoords]
  const VERSIONS_M = [
    [1, 16, 10, [1, 16], [0, 0], []],
    [2, 28, 16, [1, 28], [0, 0], [6, 18]],
    [3, 44, 26, [1, 44], [0, 0], [6, 22]],
    [4, 64, 18, [2, 32], [0, 0], [6, 26]],
    [5, 86, 24, [2, 43], [0, 0], [6, 30]],
    [6, 108, 16, [4, 27], [0, 0], [6, 34]],
    [7, 124, 18, [4, 31], [0, 0], [6, 22, 38]],
    [8, 154, 22, [2, 38], [2, 39], [6, 24, 42]],
    [9, 182, 22, [3, 36], [2, 37], [6, 26, 46]],
    [10, 216, 26, [4, 43], [1, 44], [6, 28, 50]],
  ];

  // Format information bits for ECC M (00) + mask 0..7, pre-masked with 0x5412
  const FORMAT_BITS_M = [
    0x5412, 0x5125, 0x5e7c, 0x5b4b, 0x45f9, 0x40ce, 0x4f97, 0x4aa0,
  ];

  // Version information bits for Versions 7–10
  const VERSION_BITS = {
    7: 0x07c94,
    8: 0x085bc,
    9: 0x09a99,
    10: 0x0a4d3,
  };

  function encodeBytes(text) {
    return new TextEncoder().encode(String(text));
  }

  function pickVersion(byteLen) {
    for (const spec of VERSIONS_M) {
      const [ver, totalData] = spec;
      const countBits = ver <= 9 ? 8 : 16;
      const overheadBits = 4 + countBits;
      if (Math.ceil((overheadBits + byteLen * 8) / 8) <= totalData) return spec;
    }
    throw new Error('QR payload too long for versions 1-10');
  }

  function buildCodewords(bytes, spec) {
    const [ver, totalData, ecPerBlock, g1, g2] = spec;
    const bits = [];
    const pushBits = (val, len) => {
      for (let i = len - 1; i >= 0; i -= 1) bits.push((val >>> i) & 1);
    };

    pushBits(0b0100, 4); // Byte mode
    pushBits(bytes.length, ver <= 9 ? 8 : 16);
    for (const b of bytes) pushBits(b, 8);

    const capacityBits = totalData * 8;
    const term = Math.min(4, capacityBits - bits.length);
    pushBits(0, term);
    while (bits.length % 8 !== 0) bits.push(0);

    const data = [];
    for (let i = 0; i < bits.length; i += 8) {
      let byte = 0;
      for (let j = 0; j < 8; j += 1) byte = (byte << 1) | bits[i + j];
      data.push(byte);
    }
    let padIdx = 0;
    while (data.length < totalData) {
      data.push(padIdx % 2 === 0 ? 0xec : 0x11);
      padIdx += 1;
    }

    const blocks = [];
    let offset = 0;
    for (const [count, size] of [g1, g2]) {
      for (let i = 0; i < count; i += 1) {
        const chunk = data.slice(offset, offset + size);
        offset += size;
        blocks.push({ data: chunk, ec: rsRemainder(chunk, ecPerBlock) });
      }
    }

    const out = [];
    const maxData = Math.max(...blocks.map((b) => b.data.length));
    for (let i = 0; i < maxData; i += 1) {
      for (const b of blocks) {
        if (i < b.data.length) out.push(b.data[i]);
      }
    }
    for (let i = 0; i < ecPerBlock; i += 1) {
      for (const b of blocks) out.push(b.ec[i]);
    }
    return out;
  }

  function createMatrix(ver, alignCoords) {
    const size = ver * 4 + 17;
    const modules = Array.from({ length: size }, () => new Uint8Array(size));
    const isFunc = Array.from({ length: size }, () => new Uint8Array(size));

    const setFunc = (r, c, dark) => {
      if (r < 0 || c < 0 || r >= size || c >= size) return;
      modules[r][c] = dark ? 1 : 0;
      isFunc[r][c] = 1;
    };

    const drawFinder = (tr, tc) => {
      for (let r = -1; r <= 7; r += 1) {
        for (let c = -1; c <= 7; c += 1) {
          const dist = Math.max(Math.abs(r - 3), Math.abs(c - 3));
          const dark = dist !== 2 && dist !== 4;
          setFunc(tr + r, tc + c, dark);
        }
      }
    };
    drawFinder(0, 0);
    drawFinder(0, size - 7);
    drawFinder(size - 7, 0);

    for (let i = 8; i < size - 8; i += 1) {
      setFunc(6, i, i % 2 === 0);
      setFunc(i, 6, i % 2 === 0);
    }

    for (let i = 0; i < alignCoords.length; i += 1) {
      for (let j = 0; j < alignCoords.length; j += 1) {
        if ((i === 0 && j === 0)
          || (i === 0 && j === alignCoords.length - 1)
          || (i === alignCoords.length - 1 && j === 0)) continue;
        const cr = alignCoords[i];
        const cc = alignCoords[j];
        for (let dr = -2; dr <= 2; dr += 1) {
          for (let dc = -2; dc <= 2; dc += 1) {
            setFunc(cr + dr, cc + dc, Math.max(Math.abs(dr), Math.abs(dc)) !== 1);
          }
        }
      }
    }

    // Reserve format areas + dark module
    for (let i = 0; i <= 8; i += 1) {
      if (i !== 6) {
        setFunc(8, i, false);
        setFunc(i, 8, false);
      }
    }
    for (let i = size - 8; i < size; i += 1) {
      setFunc(8, i, false);
      setFunc(i, 8, false);
    }
    setFunc(size - 8, 8, true);

    if (ver >= 7) {
      const vbits = VERSION_BITS[ver];
      for (let i = 0; i < 18; i += 1) {
        const bit = ((vbits >>> i) & 1) === 1;
        const a = Math.floor(i / 3);
        const b = size - 11 + (i % 3);
        setFunc(a, b, bit);
        setFunc(b, a, bit);
      }
    }

    return { size, modules, isFunc };
  }

  function placeData(matrix, codewords) {
    const { size, modules, isFunc } = matrix;
    let bitIdx = 0;
    const totalBits = codewords.length * 8;
    let upward = true;
    for (let col = size - 1; col >= 1; col -= 2) {
      if (col === 6) col -= 1;
      for (let step = 0; step < size; step += 1) {
        const row = upward ? size - 1 - step : step;
        for (let dx = 0; dx < 2; dx += 1) {
          const c = col - dx;
          if (isFunc[row][c]) continue;
          let bit = 0;
          if (bitIdx < totalBits) {
            bit = (codewords[bitIdx >>> 3] >>> (7 - (bitIdx & 7))) & 1;
            bitIdx += 1;
          }
          modules[row][c] = bit;
        }
      }
      upward = !upward;
    }
  }

  function maskBit(mask, r, c) {
    switch (mask) {
      case 0: return (r + c) % 2 === 0;
      case 1: return r % 2 === 0;
      case 2: return c % 3 === 0;
      case 3: return (r + c) % 3 === 0;
      case 4: return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
      case 5: return ((r * c) % 2) + ((r * c) % 3) === 0;
      case 6: return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
      case 7: return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
      default: return false;
    }
  }

  function applyFormat(modules, size, mask) {
    const bits = FORMAT_BITS_M[mask];
    const coordsA = [
      [8, 0], [8, 1], [8, 2], [8, 3], [8, 4], [8, 5], [8, 7], [8, 8],
      [7, 8], [5, 8], [4, 8], [3, 8], [2, 8], [1, 8], [0, 8],
    ];
    for (let i = 0; i < 15; i += 1) {
      const bit = (bits >>> (14 - i)) & 1;
      const [r, c] = coordsA[i];
      modules[r][c] = bit;
      if (i < 7) modules[size - 1 - i][8] = bit;
      else modules[8][size - 15 + i] = bit;
    }
  }

  function penaltyScore(modules, size) {
    let score = 0;
    // Rule 1: runs of 5+
    for (let r = 0; r < size; r += 1) {
      let runR = 1;
      let runC = 1;
      for (let i = 1; i < size; i += 1) {
        if (modules[r][i] === modules[r][i - 1]) runR += 1;
        else {
          if (runR >= 5) score += runR - 2;
          runR = 1;
        }
        if (modules[i][r] === modules[i - 1][r]) runC += 1;
        else {
          if (runC >= 5) score += runC - 2;
          runC = 1;
        }
      }
      if (runR >= 5) score += runR - 2;
      if (runC >= 5) score += runC - 2;
    }
    // Rule 2: 2x2 blocks
    for (let r = 0; r < size - 1; r += 1) {
      for (let c = 0; c < size - 1; c += 1) {
        const v = modules[r][c];
        if (v === modules[r][c + 1] && v === modules[r + 1][c] && v === modules[r + 1][c + 1]) {
          score += 3;
        }
      }
    }
    // Rule 4: dark ratio
    let dark = 0;
    for (let r = 0; r < size; r += 1) {
      for (let c = 0; c < size; c += 1) dark += modules[r][c];
    }
    const pct = (dark * 100) / (size * size);
    score += Math.floor(Math.abs(pct - 50) / 5) * 10;
    return score;
  }

  function makeMatrix(text) {
    const bytes = encodeBytes(text);
    const spec = pickVersion(bytes.length);
    const codewords = buildCodewords(bytes, spec);
    const base = createMatrix(spec[0], spec[5]);
    placeData(base, codewords);

    let best = null;
    let bestScore = Infinity;
    for (let mask = 0; mask < 8; mask += 1) {
      const candidate = base.modules.map((row, r) => {
        const next = new Uint8Array(row);
        for (let c = 0; c < base.size; c += 1) {
          if (!base.isFunc[r][c] && maskBit(mask, r, c)) next[c] ^= 1;
        }
        return next;
      });
      applyFormat(candidate, base.size, mask);
      const score = penaltyScore(candidate, base.size);
      if (score < bestScore) {
        bestScore = score;
        best = candidate;
      }
    }
    return { size: base.size, modules: best };
  }

  function toSvg(text, quietZone = 4) {
    const { size, modules } = makeMatrix(text);
    const total = size + quietZone * 2;
    const parts = [];
    for (let r = 0; r < size; r += 1) {
      for (let c = 0; c < size; c += 1) {
        if (modules[r][c]) {
          parts.push(`M${c + quietZone},${r + quietZone}h1v1h-1z`);
        }
      }
    }
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${total} ${total}" shape-rendering="crispEdges" role="img" aria-label="QR code">`
      + `<rect width="${total}" height="${total}" fill="#ffffff"/>`
      + `<path d="${parts.join('')}" fill="#000000"/>`
      + '</svg>';
  }

  globalThis.QrCode = { makeMatrix, toSvg };
})();
