// Pieces of a picture as text. Everything that a file can bring goes through
// `quote`.

export const quote = text => String(text).replace(/[&<>"\u0000-\u0008\u000b\u000c\u000e-\u001f]/g,
  sign => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[sign] ?? '');

const number = value => typeof value === 'number' ? String(Math.round(value * 100) / 100) : value;

/** An element. What is missing or `null` has no attribute. */
export function tag(name, attributes, ...inside) {
  const list = Object.entries(attributes).filter(([, value]) => value !== undefined && value !== null && value !== false)
    .map(([key, value]) => ` ${key}="${quote(number(value))}"`).join('');
  const content = inside.flat(Infinity).filter(Boolean).join('');
  return content || name === 'text' || name === 'tspan' ? `<${name}${list}>${content}</${name}>` : `<${name}${list}/>`;
}

export const at = (x, y, ...inside) => tag('g', { transform: `translate(${number(x)},${number(y)})` }, ...inside);

/** `path\`M${x},${y}\`` with short numbers. */
export const path = (parts, ...values) => parts.reduce((all, part, ix) => all + number(values[ix - 1]) + part);

export const polygon = points => `M${points.map(([x, y]) => `${number(x)},${number(y)}`).join('L')}Z`;

/** The box around everything that a picture has. */
export class Bounds {
  constructor() {
    [this.left, this.top, this.right, this.bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  }

  add(x, y, width = 0, height = 0) {
    this.left = Math.min(this.left, x);
    this.top = Math.min(this.top, y);
    this.right = Math.max(this.right, x + width);
    this.bottom = Math.max(this.bottom, y + height);
    return this;
  }

  around(x, y, width, height) {
    return this.add(x - width / 2, y - height / 2, width, height);
  }

  points(points) {
    for (const [x, y] of points) this.add(x, y);
    return this;
  }

  get width() { return Math.max(0, this.right - this.left); }
  get height() { return Math.max(0, this.bottom - this.top); }
}

/** A curve through points: straight, with steps, or a basis spline. */
export function curve(points, kind = 'basis') {
  const p = points.filter((point, ix) => !ix || Math.hypot(point[0] - points[ix - 1][0], point[1] - points[ix - 1][1]) > 0.5);
  if (p.length < 2) return p.length ? path`M${p[0][0]},${p[0][1]}` : '';
  const move = path`M${p[0][0]},${p[0][1]}`;
  if (kind === 'linear' || p.length === 2) return move + p.slice(1).map(([x, y]) => path`L${x},${y}`).join('');
  if (kind.startsWith('step')) {
    let d = move, [x, y] = p[0];
    for (const [nx, ny] of p.slice(1)) {
      if (kind === 'stepBefore') d += path`V${ny}H${nx}`;
      else if (kind === 'stepAfter') d += path`H${nx}V${ny}`;
      else d += path`H${(x + nx) / 2}V${ny}H${nx}`;
      [x, y] = [nx, ny];
    }
    return d;
  }
  if (kind.startsWith('monotone') || kind === 'cardinal' || kind === 'catmullRom' || kind === 'natural') {
    let d = move;
    for (let ix = 0; ix < p.length - 1; ix++) {
      const [a, b, c, e] = [p[ix - 1] ?? p[ix], p[ix], p[ix + 1], p[ix + 2] ?? p[ix + 1]];
      d += path`C${b[0] + (c[0] - a[0]) / 6},${b[1] + (c[1] - a[1]) / 6} ${c[0] - (e[0] - b[0]) / 6},${c[1] - (e[1] - b[1]) / 6} ${c[0]},${c[1]}`;
    }
    return d;
  }
  // The spline of `d3.curveBasis`: it begins and ends in the first and the last point.
  const [first, second] = p;
  let d = move + path`L${(5 * first[0] + second[0]) / 6},${(5 * first[1] + second[1]) / 6}`;
  for (let ix = 1; ix < p.length; ix++) {
    const [a, b, c] = [p[ix - 1], p[ix], p[ix + 1] ?? p[ix]];
    d += path`C${(2 * a[0] + b[0]) / 3},${(2 * a[1] + b[1]) / 3} ${(a[0] + 2 * b[0]) / 3},${(a[1] + 2 * b[1]) / 3} ${(a[0] + 4 * b[0] + c[0]) / 6},${(a[1] + 4 * b[1] + c[1]) / 6}`;
  }
  const last = p.at(-1);
  return d + path`L${last[0]},${last[1]}`;
}

/** Where the way from the middle to `target` leaves a shape. */
export function leave([x, y], outline, target) {
  const [dx, dy] = [target[0] - x, target[1] - y];
  if (!dx && !dy) return [x, y];
  let best = null;
  outline.forEach((from, ix) => {
    const to = outline[(ix + 1) % outline.length];
    const [ax, ay, bx, by] = [from[0], from[1], to[0] - from[0], to[1] - from[1]];
    const under = dx * by - dy * bx;
    if (Math.abs(under) < 1e-9) return;
    const far = (ax * by - ay * bx) / under, along = (ax * dy - ay * dx) / under;
    if (far >= 0 && along >= -1e-6 && along <= 1 + 1e-6 && (best === null || far > best)) best = far;
  });
  return best === null ? [x, y] : [x + dx * best, y + dy * best];
}

/** Take a part of the way away at the end, to have room for the head of an arrow. */
export function shorten(points, by) {
  const list = [...points];
  while (by > 0 && list.length > 1) {
    const [x, y] = list.at(-1), [px, py] = list.at(-2);
    const length = Math.hypot(x - px, y - py);
    if (length > by) {
      list[list.length - 1] = [x - (x - px) * by / length, y - (y - py) * by / length];
      return list;
    }
    if (list.length === 2) return points;
    list.pop();
    by -= length;
  }
  return list;
}

/** The point in the middle of a way. */
export function halfway(points) {
  let left = points.slice(1).reduce((sum, [x, y], ix) => sum + Math.hypot(x - points[ix][0], y - points[ix][1]), 0) / 2;
  for (let ix = 1; ix < points.length; ix++) {
    const [[ax, ay], [bx, by]] = [points[ix - 1], points[ix]];
    const length = Math.hypot(bx - ax, by - ay);
    if (length >= left && length) return [ax + (bx - ax) * left / length, ay + (by - ay) * left / length];
    left -= length;
  }
  return points[0];
}

/**
 * The end of a line. `kind` is one of `arrow`, `open`, `cross`, `circle`,
 * `triangle` (empty), `diamond`, `diamond-empty`, `ball`, and those of
 * tables: `one`, `zero-one`, `many`, `one-many`. The result has its drawing
 * and how much shorter the line has to be.
 */
export function head(kind, tip, from, color, empty, width = 1) {
  const angle = Math.atan2(tip[1] - from[1], tip[0] - from[0]) * 180 / Math.PI;
  const size = width > 2 ? 1.25 : 1;
  const put = (...inside) => tag('g', { transform: `translate(${number(tip[0])},${number(tip[1])}) rotate(${number(angle)})${size === 1 ? '' : ` scale(${size})`}` }, ...inside);
  const full = (d, fill = color) => tag('path', { d, fill, stroke: color, 'stroke-width': 1, 'stroke-linejoin': 'round' });
  const line = d => tag('path', { d, fill: 'none', stroke: color, 'stroke-width': 1.3, 'stroke-linecap': 'round' });
  switch (kind) {
    case 'arrow': return [put(full('M0,0L-9,-4.5L-9,4.5Z')), 7 * size];
    case 'open': return [put(line('M-9,-5L0,0L-9,5')), 1];
    case 'cross': return [put(line('M-9,-4L-1,4M-9,4L-1,-4')), 5];
    case 'circle': return [put(tag('circle', { cx: -5, cy: 0, r: 4.5, fill: color, stroke: color })), 8 * size];
    case 'ball': return [put(tag('circle', { cx: -6, cy: 0, r: 5.5, fill: empty, stroke: color, 'stroke-width': 1.2 })), 11.5];
    case 'triangle': return [put(full('M0,0L-15,-8L-15,8Z', empty)), 15];
    case 'diamond': return [put(full('M0,0L-9,-5L-18,0L-9,5Z')), 17];
    case 'diamond-empty': return [put(full('M0,0L-9,-5L-18,0L-9,5Z', empty)), 18];
    case 'one': return [put(line('M-6,-7V7M-11,-7V7')), 0];
    case 'zero-one': return [put(line('M-6,-7V7'), tag('circle', { cx: -15, cy: 0, r: 5, fill: empty, stroke: color, 'stroke-width': 1.2 })), 0];
    case 'many': return [put(line('M0,-8L-12,0L0,8'), tag('circle', { cx: -18, cy: 0, r: 5, fill: empty, stroke: color, 'stroke-width': 1.2 })), 0];
    case 'one-many': return [put(line('M0,-8L-12,0L0,8M-16,-7V7')), 0];
    default: return ['', 0];
  }
}
