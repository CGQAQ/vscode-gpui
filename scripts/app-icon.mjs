// Make the icon files of the app from the two drawings in assets/icon. Run it
// after a change of a drawing, and commit what it writes. A build needs only
// the files. The small drawing is for sizes where thin lines would blur.
import { readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { crc32, deflateSync } from 'node:zlib';

export const folder = resolve(import.meta.dirname, '../assets/icon');
export const windowsSizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
// The names that macOS gives to PNG pictures of these sizes.
export const macSizes = { ic11: 32, ic12: 64, ic07: 128, ic13: 256, ic08: 256, ic14: 512, ic09: 512, ic10: 1024 };
// The tile of an icon of macOS is that wide. The rest is its margin.
const macTile = 824 / 1024;

const color = text => text.match(/[0-9a-f]{2}/gi).map(part => parseInt(part, 16));
const clamp = value => Math.min(1, Math.max(0, value));

/** Read a drawing. It can have rectangles, lines with corners and gradients. */
export function read(svg) {
  const elements = [...svg.matchAll(/<(\w+)([^>]*?)\/?>/g)].map(([, name, text]) =>
    [name, Object.fromEntries([...text.matchAll(/([\w-]+)="([^"]*)"/g)].map(match => match.slice(1)))]);
  const gradients = {};
  const shapes = [];
  let width, tile, gradient;
  for (const [name, at] of elements) {
    const [x, y, w, h, rx] = ['x', 'y', 'width', 'height', 'rx'].map(key => Number(at[key] ?? 0));
    if (name === 'svg') width = Number(at.viewBox.split(' ')[2]);
    else if (name === 'linearGradient') {
      gradient = gradients[`url(#${at.id})`] = { line: ['x1', 'y1', 'x2', 'y2'].map(key => Number(at[key])), stops: [] };
    } else if (name === 'stop') gradient.stops.push(color(at['stop-color']));
    else if (name === 'rect') {
      const [cx, cy] = [x + w / 2, y + h / 2];
      tile ??= w / width;
      shapes.push({ fill: at.fill, distance: (px, py, step) => {
        // Straight edges are sharp where a whole pixel ends.
        const [dx, dy] = [[px, cx, w], [py, cy, h]].map(([at, center, length]) =>
          Math.abs(at - center) - Math.max(1, Math.round(length / 2 / step - 0.1)) * step + rx);
        return Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) + Math.min(Math.max(dx, dy), 0) - rx;
      } });
    } else if (name === 'path') {
      const points = at.d.split(/[ML]/).slice(1).map(point => point.trim().split(' ').map(Number));
      const parts = points.slice(1).map((end, i) => [points[i], end]);
      shapes.push({ fill: at.stroke, distance: (px, py) => Math.min(...parts.map(([[ax, ay], [bx, by]]) => {
        const [vx, vy] = [bx - ax, by - ay];
        const t = clamp(((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy));
        return Math.hypot(px - ax - t * vx, py - ay - t * vy);
      })) - Number(at['stroke-width']) / 2 });
    } else throw new Error('The script cannot draw <' + name + '>.');
  }
  for (const shape of shapes) {
    const { line: [x1, y1, x2, y2], stops } = gradients[shape.fill] ??
      { line: [0, 0, 1, 0], stops: [color(shape.fill), color(shape.fill)] };
    const length = (x2 - x1) ** 2 + (y2 - y1) ** 2;
    shape.ink = (x, y) => {
      const t = clamp(((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / length);
      return stops[0].map((from, i) => from + (stops[1][i] - from) * t);
    };
  }
  return { width, tile, shapes };
}

/** The pixels of a drawing: red, green, blue and alpha of each one. */
export function draw({ width, shapes }, size, scale = 1) {
  const step = width / size / scale;
  const at = pixel => width / 2 + (pixel + 0.5 - size / 2) * step;
  const pixels = Buffer.alloc(size * size * 4);
  for (let row = 0; row < size; row++) for (let column = 0; column < size; column++) {
    const [x, y] = [at(column), at(row)];
    let [below, alpha] = [[0, 0, 0], 0];
    for (const { distance, ink } of shapes) {
      const cover = clamp(0.5 - distance(x, y, step) / step);
      if (!cover) continue;
      const top = ink(x, y);
      below = below.map((value, i) => value * (1 - cover) + top[i] * cover);
      alpha = alpha * (1 - cover) + cover;
    }
    if (!alpha) continue;
    pixels.set([...below.map(value => Math.round(value / alpha)), Math.round(alpha * 255)], (row * size + column) * 4);
  }
  return pixels;
}

export function png(pixels, size) {
  const part = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(size, 0);
  head.writeUInt32BE(size, 4);
  head.set([8, 6], 8);
  const rows = Array.from({ length: size }, (_, row) =>
    [Buffer.alloc(1), pixels.subarray(row * size * 4, (row + 1) * size * 4)]).flat();
  return Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), part('IHDR', head),
    part('IDAT', deflateSync(Buffer.concat(rows), { level: 9 })), part('IEND', Buffer.alloc(0))]);
}

/** A picture as older programs read it: from the last row to the first. */
function bitmap(pixels, size) {
  const head = Buffer.alloc(40);
  head.writeUInt32LE(40, 0);
  head.writeInt32LE(size, 4);
  // The mask below the picture counts, too. It is empty, because there is alpha.
  head.writeInt32LE(size * 2, 8);
  head.writeUInt16LE(1, 12);
  head.writeUInt16LE(32, 14);
  const rows = Buffer.alloc(size * size * 4);
  for (let row = 0; row < size; row++) pixels.copy(rows, (size - 1 - row) * size * 4, row * size * 4, (row + 1) * size * 4);
  for (let i = 0; i < rows.length; i += 4) [rows[i], rows[i + 2]] = [rows[i + 2], rows[i]];
  return Buffer.concat([head, rows, Buffer.alloc(Math.ceil(size / 32) * 4 * size)]);
}

export function ico(pictures) {
  const head = Buffer.alloc(6 + 16 * pictures.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pictures.length, 4);
  let offset = head.length;
  const files = pictures.map(([size, pixels], i) => {
    const data = size <= 64 ? bitmap(pixels, size) : png(pixels, size);
    head.set([size % 256, size % 256], 6 + 16 * i);
    head.writeUInt16LE(1, 10 + 16 * i);
    head.writeUInt16LE(32, 12 + 16 * i);
    head.writeUInt32LE(data.length, 14 + 16 * i);
    head.writeUInt32LE(offset, 18 + 16 * i);
    offset += data.length;
    return data;
  });
  return Buffer.concat([head, ...files]);
}

export function icns(pictures) {
  const part = (name, data) => {
    const head = Buffer.alloc(8);
    head.write(name, 'latin1');
    head.writeUInt32BE(data.length + 8, 4);
    return Buffer.concat([head, data]);
  };
  return part('icns', Buffer.concat(pictures.map(([name, data]) => part(name, data))));
}

/** The files by name. */
export function make(large, small) {
  const pixels = (size, tile) => {
    const drawing = size <= 32 ? small : large;
    return draw(drawing, size, tile && tile / drawing.tile);
  };
  return {
    'code-gpui.ico': ico(windowsSizes.map(size => [size, pixels(size)])),
    'code-gpui.icns': icns(Object.entries(macSizes).map(([name, size]) => [name, png(pixels(size, macTile), size)])),
    'code-gpui.png': png(pixels(128), 128),
  };
}

export const drawings = () => ['code-gpui.svg', 'code-gpui-small.svg'].map(name => read(readFileSync(join(folder, name), 'utf8')));

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  for (const [name, data] of Object.entries(make(...drawings()))) {
    writeFileSync(join(folder, name), data);
    console.log(`${name}: ${data.length} bytes`);
  }
}
