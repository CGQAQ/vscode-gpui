import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { inflateSync } from 'node:zlib';
import { draw, drawings, folder, macSizes, make, read, windowsSizes } from './app-icon.mjs';

/** The size and the rows of a PNG file. Each row starts with a zero. */
function pixels(png) {
  assert.equal(png.toString('latin1', 1, 4), 'PNG');
  const data = png.indexOf('IDAT');
  return [png.readUInt32BE(16), inflateSync(png.subarray(data + 4, data + 4 + png.readUInt32BE(data - 4)))];
}

function windows(ico) {
  return Array.from({ length: ico.readUInt16LE(4) }, (_, i) => {
    const at = 6 + 16 * i;
    const start = ico.readUInt32LE(at + 12);
    const data = ico.subarray(start, start + ico.readUInt32LE(at + 8));
    const size = ico[at] || 256;
    if (data[0] !== 40) return pixels(data);
    assert.deepEqual([data.readInt32LE(4), data.readInt32LE(8)], [size, size * 2]);
    return [size, data];
  });
}

function mac(icns) {
  assert.deepEqual([icns.toString('latin1', 0, 4), icns.readUInt32BE(4)], ['icns', icns.length]);
  const parts = [];
  for (let at = 8; at < icns.length; at += icns.readUInt32BE(at + 4)) {
    parts.push([icns.toString('latin1', at, at + 4), ...pixels(icns.subarray(at + 8, at + icns.readUInt32BE(at + 4)))]);
  }
  return parts;
}

test('the committed files show the drawings', () => {
  const made = make(...drawings());
  const files = Object.fromEntries(Object.keys(made).map(name => [name, readFileSync(join(folder, name))]));
  const all = files => [...windows(files['code-gpui.ico']), ...mac(files['code-gpui.icns']).map(part => part.slice(1)),
    pixels(files['code-gpui.png'])];
  // Another version of Node.js can pack or round them a little differently.
  const wanted = all(made);
  all(files).forEach(([size, data], i) => {
    assert.equal(size, wanted[i][0]);
    assert.equal(data.length, wanted[i][1].length);
    assert.ok(data.every((value, at) => Math.abs(value - wanted[i][1][at]) <= 1), `Run scripts/app-icon.mjs, ${size} pixels`);
  });
  assert.deepEqual(windows(files['code-gpui.ico']).map(([size]) => size), windowsSizes);
  assert.deepEqual(mac(files['code-gpui.icns']).map(([name, size]) => [name, size]), Object.entries(macSizes));
});

test('drawings have sharp straight edges, clear corners and the margin of macOS', () => {
  const [large, small] = drawings();
  const at = (picture, size, x, y) => [...picture.subarray((y * size + x) * 4, (y * size + x) * 4 + 4)];
  for (const size of [16, 20, 24, 32]) {
    const picture = draw(small, size);
    assert.equal(at(picture, size, 0, 0)[3] < 128, true);
    assert.deepEqual(at(picture, size, size / 2, size / 2), [0xff, 0xd1, 0x66, 255]);
    assert.deepEqual(at(picture, size, size / 2 - 1, size / 2), [0xff, 0xd1, 0x66, 255]);
    assert.equal(at(picture, size, 0, size / 2)[3], 255);
  }
  const picture = draw(large, 1024, 824 / 1024 / large.tile);
  assert.deepEqual([99, 100, 923, 924].map(x => at(picture, 1024, x, 512)[3]), [0, 255, 255, 0]);
  assert.throws(() => read('<svg viewBox="0 0 1 1"><circle r="1"/></svg>'), /<circle>/);
});
