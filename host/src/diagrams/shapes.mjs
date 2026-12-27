// The shapes of nodes. Each one tells its size for a text of `w` by `h`, and
// then its lines around the middle. The first path has the fill of the node.
import { path, polygon, tag } from './svg.mjs';

const round = (w, h, r, x = -w / 2, y = -h / 2) =>
  path`M${x + r},${y}H${x + w - r}A${r},${r} 0 0 1 ${x + w},${y + r}V${y + h - r}A${r},${r} 0 0 1 ${x + w - r},${y + h}H${x + r}A${r},${r} 0 0 1 ${x},${y + h - r}V${y + r}A${r},${r} 0 0 1 ${x + r},${y}Z`;
const box = (w, h, x = -w / 2, y = -h / 2) => path`M${x},${y}H${x + w}V${y + h}H${x}Z`;
const ellipse = (rx, ry, x = 0, y = 0) => path`M${x - rx},${y}A${rx},${ry} 0 1 1 ${x + rx},${y}A${rx},${ry} 0 1 1 ${x - rx},${y}Z`;
const oval = (w, h) => Array.from({ length: 32 }, (_, ix) => [w / 2 * Math.cos(ix * Math.PI / 16), h / 2 * Math.sin(ix * Math.PI / 16)]);
const corners = (w, h) => [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]];
/** The outline of a box with round sides. */
const pill = (w, h) => {
  const r = h / 2, side = sign => Array.from({ length: 9 }, (_, ix) => {
    const angle = (ix / 8 - 0.5) * Math.PI;
    return [sign * (w / 2 - r + r * Math.cos(angle)), sign * r * Math.sin(angle)];
  });
  return [...side(1), ...side(-1)];
};
const wave = (w, h, deep) => path`M${-w / 2},${-h / 2}H${w / 2}V${h / 2 - deep}C${w / 4},${h / 2 - 3 * deep} ${0},${h / 2 - deep} ${0},${h / 2 - deep}S${-w / 4},${h / 2 + deep} ${-w / 2},${h / 2 - deep}Z`;

const plain = (more = [30, 24]) => ({ size: (w, h) => [w + more[0], h + more[1]], draw: (w, h) => [box(w, h)] });
/** A shape with straight sides, from its corners. */
const straight = (size, points) => ({ size, draw: (w, h) => [polygon(points(w, h))], outline: points });
const small = (wide, high, draw, outline = oval) => ({ size: () => [wide, high], draw, outline, bare: true });

const SHAPES = {
  rect: plain(),
  rounded: { size: (w, h) => [w + 30, h + 24], draw: (w, h) => [round(w, h, 6)] },
  stadium: { size: (w, h) => [w + 24 + (h + 14) / 2, h + 18], draw: (w, h) => [round(w, h, h / 2)], outline: pill },
  subroutine: { size: (w, h) => [w + 46, h + 24], draw: (w, h) => [box(w, h), path`M${-w / 2 + 8},${-h / 2}V${h / 2}M${w / 2 - 8},${-h / 2}V${h / 2}`] },
  cylinder: {
    size: (w, h) => [w + 24, h + 28 + rim(w + 24)],
    draw: (w, h) => { const r = rim(w); return [path`M${-w / 2},${-h / 2 + r}A${w / 2},${r} 0 0 1 ${w / 2},${-h / 2 + r}V${h / 2 - r}A${w / 2},${r} 0 0 1 ${-w / 2},${h / 2 - r}Z`, path`M${-w / 2},${-h / 2 + r}A${w / 2},${r} 0 0 0 ${w / 2},${-h / 2 + r}`]; },
    shift: w => [0, rim(w) / 2],
  },
  circle: { size: (w, h) => { const d = Math.max(w, h) + 22; return [d, d]; }, draw: w => [ellipse(w / 2, w / 2)], outline: oval },
  doublecircle: { size: (w, h) => { const d = Math.max(w, h) + 32; return [d, d]; }, draw: w => [ellipse(w / 2, w / 2), ellipse(w / 2 - 5, w / 2 - 5)], outline: oval },
  ellipse: { size: (w, h) => [w * 1.2 + 26, h * 1.3 + 18], draw: (w, h) => [ellipse(w / 2, h / 2)], outline: oval },
  odd: straight((w, h) => [w + 24 + (h + 20) / 2, h + 20], (w, h) => [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2], [-w / 2 + h / 4 + 4, 0]]),
  diamond: straight((w, h) => { const d = w + h + 14; return [d, Math.max(d * 0.72, h * 2.4)]; }, (w, h) => [[0, -h / 2], [w / 2, 0], [0, h / 2], [-w / 2, 0]]),
  hexagon: straight((w, h) => [w + 24 + (h + 16) / 2, h + 20], (w, h) => { const c = h / 4 + 3; return [[-w / 2 + c, -h / 2], [w / 2 - c, -h / 2], [w / 2, 0], [w / 2 - c, h / 2], [-w / 2 + c, h / 2], [-w / 2, 0]]; }),
  'lean-r': straight((w, h) => [w + 30 + (h + 20) / 2, h + 20], (w, h) => [[-w / 2 + h / 2, -h / 2], [w / 2, -h / 2], [w / 2 - h / 2, h / 2], [-w / 2, h / 2]]),
  'lean-l': straight((w, h) => [w + 30 + (h + 20) / 2, h + 20], (w, h) => [[-w / 2, -h / 2], [w / 2 - h / 2, -h / 2], [w / 2, h / 2], [-w / 2 + h / 2, h / 2]]),
  'trap-b': straight((w, h) => [w + 34 + (h + 20) / 2, h + 20], (w, h) => [[-w / 2 + h / 2, -h / 2], [w / 2 - h / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]]),
  'trap-t': straight((w, h) => [w + 34 + (h + 20) / 2, h + 20], (w, h) => [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2 - h / 2, h / 2], [-w / 2 + h / 2, h / 2]]),
  plain: { size: (w, h) => [w + 18, h + 10], draw: (w, h) => [round(w, h, 5)] },
  text: { size: (w, h) => [w + 8, h + 8], draw: () => [], naked: true },
  doc: { size: (w, h) => [w + 30, h + 34], draw: (w, h) => [wave(w, h, 7)], shift: () => [0, -5] },
  docs: { size: (w, h) => [w + 42, h + 46], draw: (w, h) => [6, 0, -6].map(by => moved(by, -by, wave(w - 12, h - 12, 6))), shift: () => [-6, 1], stacked: true },
  'lin-doc': { size: (w, h) => [w + 42, h + 34], draw: (w, h) => [wave(w, h, 7), path`M${-w / 2 + 10},${-h / 2}V${h / 2 - 5}`], shift: () => [5, -5] },
  delay: { size: (w, h) => [w + 28 + h / 2, h + 20], draw: (w, h) => [path`M${-w / 2},${-h / 2}H${w / 2 - h / 2}A${h / 2},${h / 2} 0 0 1 ${w / 2 - h / 2},${h / 2}H${-w / 2}Z`] },
  'h-cyl': { size: (w, h) => [w + 44, h + 22], draw: (w, h) => [path`M${-w / 2 + 8},${-h / 2}H${w / 2 - 8}A8,${h / 2} 0 0 1 ${w / 2 - 8},${h / 2}H${-w / 2 + 8}A8,${h / 2} 0 0 1 ${-w / 2 + 8},${-h / 2}Z`, path`M${w / 2 - 8},${-h / 2}A8,${h / 2} 0 0 0 ${w / 2 - 8},${h / 2}`] },
  'lin-cyl': {
    size: (w, h) => [w + 24, h + 36 + rim(w + 24)],
    draw: (w, h) => { const [body, top] = SHAPES.cylinder.draw(w, h), r = rim(w); return [body, top, path`M${-w / 2},${-h / 2 + r + 8}A${w / 2},${r} 0 0 0 ${w / 2},${-h / 2 + r + 8}`]; },
    shift: w => [0, rim(w) / 2 + 4],
  },
  'curv-trap': { size: (w, h) => [w + 56, h + 24], draw: (w, h) => [path`M${-w / 2},0L${-w / 2 + 16},${-h / 2}H${w / 2 - 14}A14,${h / 2} 0 0 1 ${w / 2 - 14},${h / 2}H${-w / 2 + 16}Z`] },
  'div-rect': { size: (w, h) => [w + 30, h + 32], draw: (w, h) => [box(w, h), path`M${-w / 2},${-h / 2 + 10}H${w / 2}`], shift: () => [0, 5] },
  tri: { ...straight((w, h) => [w + 2 * h + 10, h * 2 + 18], (w, h) => [[0, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]]), shift: (w, h) => [0, h / 5] },
  'flip-tri': { ...straight((w, h) => [w + 2 * h + 10, h * 2 + 18], (w, h) => [[-w / 2, -h / 2], [w / 2, -h / 2], [0, h / 2]]), shift: (w, h) => [0, -h / 5] },
  'win-pane': { size: (w, h) => [w + 36, h + 30], draw: (w, h) => [box(w, h), path`M${-w / 2 + 8},${-h / 2}V${h / 2}M${-w / 2},${-h / 2 + 8}H${w / 2}`], shift: () => [4, 4] },
  'notch-pent': straight((w, h) => [w + 34, h + 24], (w, h) => [[-w / 2 + 12, -h / 2], [w / 2 - 12, -h / 2], [w / 2, -h / 2 + 12], [w / 2, h / 2], [-w / 2, h / 2], [-w / 2, -h / 2 + 12]]),
  'sl-rect': straight((w, h) => [w + 30, h + 36], (w, h) => [[-w / 2, -h / 2 + 14], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]]),
  'st-rect': { size: (w, h) => [w + 42, h + 36], draw: (w, h) => [box(w - 12, h - 12, -w / 2 + 12, -h / 2), box(w - 12, h - 12, -w / 2 + 6, -h / 2 + 6), box(w - 12, h - 12, -w / 2, -h / 2 + 12)], shift: () => [-6, 6], stacked: true },
  flag: { size: (w, h) => [w + 30, h + 44], draw: (w, h) => [path`M${-w / 2},${-h / 2 + 7}C${-w / 4},${-h / 2 + 21} 0,${-h / 2 + 7} 0,${-h / 2 + 7}S${w / 4},${-h / 2 - 7} ${w / 2},${-h / 2 + 7}V${h / 2 - 7}C${w / 4},${h / 2 - 21} 0,${h / 2 - 7} 0,${h / 2 - 7}S${-w / 4},${h / 2 + 7} ${-w / 2},${h / 2 - 7}Z`] },
  'bow-rect': { size: (w, h) => [w + 44, h + 24], draw: (w, h) => [path`M${-w / 2 + 8},${-h / 2}H${w / 2}A10,${h / 2} 0 0 0 ${w / 2},${h / 2}H${-w / 2 + 8}A10,${h / 2} 0 0 1 ${-w / 2 + 8},${-h / 2}Z`] },
  'tag-rect': { size: (w, h) => [w + 34, h + 28], draw: (w, h) => [box(w, h), path`M${w / 2 - 12},${h / 2}L${w / 2},${h / 2 - 12}`] },
  'tag-doc': { size: (w, h) => [w + 34, h + 36], draw: (w, h) => [wave(w, h, 7), path`M${w / 2 - 16},${h / 2 - 13}L${w / 2},${h / 2 - 22}`], shift: () => [0, -5] },
  'notch-rect': straight((w, h) => [w + 34, h + 24], (w, h) => [[-w / 2 + 12, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2], [-w / 2, -h / 2 + 12]]),
  // Someone: a head and shoulders above the text.
  person: { size: (w, h) => [Math.max(w + 30, 110), h + 62], draw: (w, h) => [path`M${-w / 2},${-h / 2 + 46}a8,8 0 0 1 8,-8H${w / 2 - 8}a8,8 0 0 1 8,8V${h / 2 - 8}a8,8 0 0 1 -8,8H${-w / 2 + 8}a8,8 0 0 1 -8,-8ZM-19,${-h / 2 + 20}a19,19 0 1 0 38,0a19,19 0 1 0 -38,0Z`], shift: () => [0, 19] },
  brace: { size: (w, h) => [w + 30, h + 14], draw: (w, h) => ['', left(w, h)], naked: true, shift: () => [6, 0] },
  'brace-r': { size: (w, h) => [w + 30, h + 14], draw: (w, h) => ['', right(w, h)], naked: true, shift: () => [-6, 0] },
  braces: { size: (w, h) => [w + 40, h + 14], draw: (w, h) => ['', left(w, h) + right(w, h)], naked: true },
  cloud: { size: (w, h) => [w * 1.15 + 34, h * 1.3 + 34], draw: (w, h) => [cloud(w, h)], outline: oval },
  bang: straight((w, h) => [w * 1.2 + 40, h * 1.4 + 40], (w, h) => Array.from({ length: 28 }, (_, ix) => { const far = ix % 2 ? 0.4 : 0.5; return [w * far * Math.cos(ix * Math.PI / 14), h * far * Math.sin(ix * Math.PI / 14)]; })),
  start: small(16, 16, () => [ellipse(8, 8)]),
  end: small(18, 18, () => [ellipse(9, 9), ellipse(5, 5)]),
  filled: small(14, 14, () => [ellipse(7, 7)]),
  'cross-circ': small(34, 34, () => [ellipse(17, 17), 'M-12,-12L12,12M12,-12L-12,12']),
  fork: small(80, 8, (w, h) => [box(w, h)], corners),
  'fork-high': small(8, 80, (w, h) => [box(w, h)], corners),
  hourglass: small(34, 34, () => [polygon([[-15, -17], [15, -17], [-15, 17], [15, 17]])], corners),
  bolt: small(30, 44, () => [polygon([[6, -22], [-13, 4], [0, 4], [-6, 22], [13, -5], [1, -5]])], corners),
};

function rim(w) { return Math.min(16, 5 + w / 22); }
function left(w, h) { return path`M${-w / 2 + 10},${-h / 2}q-5,0 -5,5V-5q0,5 -5,5q5,0 5,5V${h / 2 - 5}q0,5 5,5`; }
function right(w, h) { return path`M${w / 2 - 10},${-h / 2}q5,0 5,5V-5q0,5 5,5q-5,0 -5,5V${h / 2 - 5}q0,5 -5,5`; }
/** A path that begins with one large `M` and has only `H`, `V`, `C`, `S` and `Z` moves as a whole. */
function moved(dx, dy, d) {
  return d.replace(/([MHVCSL])([^MHVCSLZ]*)/g, (_, name, list) => {
    const numbers = list.match(/-?[\d.]+/g).map(Number);
    return name + numbers.map((value, ix) => Math.round((value + (name === 'H' ? dx : name === 'V' ? dy : ix % 2 ? dy : dx)) * 100) / 100).join(',');
  });
}
function cloud(w, h) {
  const points = Array.from({ length: 9 }, (_, ix) => [w * 0.44 * Math.cos(ix * Math.PI / 4.5 - 2.6), h * 0.42 * Math.sin(ix * Math.PI / 4.5 - 2.6)]);
  return points.reduce((d, [x, y], ix) => {
    const [nx, ny] = points[(ix + 1) % points.length], r = Math.hypot(nx - x, ny - y) * 0.56;
    return d + path`A${r},${r} 0 0 1 ${nx},${ny}`;
  }, path`M${points[0][0]},${points[0][1]}`) + 'Z';
}

// The names that a file can use after `@{ shape: … }`.
const OTHERS = {
  rect: 'proc process rectangle square', rounded: 'event round', stadium: 'terminal pill', subroutine: 'subproc subprocess fr-rect framed-rectangle',
  cylinder: 'cyl db database', circle: 'circ', doublecircle: 'dbl-circ double-circle', diamond: 'diam decision question rhombus', hexagon: 'hex prepare',
  'lean-r': 'in-out lean-right lean_right', 'lean-l': 'out-in lean-left lean_left', 'trap-b': 'priority trapezoid trapezoid-bottom', 'trap-t': 'manual inv-trapezoid inv_trapezoid trapezoid-top',
  doc: 'document', docs: 'documents st-doc stacked-document', 'lin-doc': 'lined-document', delay: 'half-rounded-rectangle', 'h-cyl': 'das horizontal-cylinder', 'lin-cyl': 'disk lined-cylinder',
  'curv-trap': 'display curved-trapezoid', 'div-rect': 'div-proc divided-process divided-rectangle', tri: 'extract triangle', 'flip-tri': 'manual-file flipped-triangle', 'win-pane': 'internal-storage window-pane',
  'notch-pent': 'loop-limit notched-pentagon', 'sl-rect': 'manual-input sloped-rectangle', 'st-rect': 'procs processes stacked-rectangle', flag: 'paper-tape', 'bow-rect': 'stored-data bow-tie-rectangle',
  'tag-rect': 'tag-proc tagged-process tagged-rectangle', 'tag-doc': 'tagged-document', 'notch-rect': 'card notched-rectangle', brace: 'comment brace-l', start: 'sm-circ small-circle', end: 'fr-circ framed-circle stop',
  filled: 'f-circ junction', 'cross-circ': 'summary crossed-circle', fork: 'join', hourglass: 'collate', bolt: 'com-link lightning-bolt', odd: 'rect_left_inv_arrow', 'lin-rect': '', subproc: '',
};
const NAMES = new Map(Object.entries(OTHERS).flatMap(([name, others]) => [name, ...others.split(' ').filter(Boolean)].map(other => [other, name])));
for (const name of Object.keys(SHAPES)) NAMES.set(name, name);
SHAPES['lin-rect'] = { size: (w, h) => [w + 42, h + 24], draw: (w, h) => [box(w, h), path`M${-w / 2 + 10},${-h / 2}V${h / 2}`], shift: () => [5, 0] };
for (const name of ['lin-rect', 'lined-rectangle', 'lined-process', 'lin-proc', 'shaded-process']) NAMES.set(name, 'lin-rect');

export const known = name => NAMES.get(String(name).toLowerCase()) ?? null;

/** A node: its size, its outline around the middle, and `draw(x, y)`. */
export function node(kind, label, words, look) {
  const shape = SHAPES[kind] ?? SHAPES.rect;
  const [width, height] = shape.size(label.width, label.height);
  const outline = (shape.outline ?? corners)(width, height);
  return {
    width, height, outline,
    draw(x, y, more = {}) {
      const { fill, stroke, color, thick = 1.2, dash, opacity, inner } = look;
      const strong = kind === 'start' || kind === 'filled' || kind.startsWith('fork') || kind === 'end';
      const parts = shape.draw(width, height).map((d, ix) => d && tag('path', {
        d,
        fill: strong && ix !== 1 ? (kind === 'end' ? 'none' : inner ?? stroke) : strong ? inner ?? stroke : shape.stacked || !ix ? shape.naked ? 'none' : fill : 'none',
        stroke: strong ? inner ?? stroke : stroke, 'stroke-width': thick, 'stroke-dasharray': dash, 'stroke-linejoin': 'round',
      }));
      const [dx, dy] = shape.shift?.(width, height) ?? [0, 0];
      const text = shape.bare ? '' : words.draw(label, dx, dy, color);
      return tag('g', { transform: `translate(${Math.round(x * 100) / 100},${Math.round(y * 100) / 100})`, opacity, ...more }, parts, text);
    },
  };
}
