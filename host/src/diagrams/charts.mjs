// Diagrams with numbers: pies, bars and lines, quadrants, spiders and flows.
import { faint, mix, on } from './colors.mjs';
import { depth, Mistake, unquoted } from './source.mjs';
import { Bounds, path, tag } from './svg.mjs';

const wrong = (what, line, number) => { throw new Mistake(`This doesn't belong into ${what}: "${line.trim().slice(0, 50)}"`, number); };
const NUMBER = '[-+]?(?:\\d+\\.?\\d*|\\.\\d+)';
/** A number with as few digits as it needs. */
const short = value => String(Math.round(value * 1000) / 1000);

export function pie(source, { words, colors }) {
  const slices = [];
  let shows = false;
  source.lines.forEach(({ text, number }, ix) => {
    let line = text.trim(), found;
    if (!ix) {
      line = line.replace(/^pie\b\s*/, '');
      if (/^showData\b/.test(line)) [shows, line] = [true, line.replace(/^showData\b\s*/, '')];
    }
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = new RegExp(`^("[^"]*"|'[^']*')\\s*:\\s*(${NUMBER})$`).exec(line))) {
      const value = Number(found[2]);
      if (value < 0) throw new Mistake('A part of a pie can\'t be less than zero.', number);
      slices.push({ name: found[1].slice(1, -1), value });
    } else if (/^showData$/.test(line)) shows = true;
    else if (line) wrong('a pie', line, number);
  });
  const sum = slices.reduce((all, { value }) => all + value, 0), radius = 150;
  const bounds = new Bounds().around(0, 0, 2 * radius, 2 * radius);
  const drawn = [], rows = [];
  let angle = -Math.PI / 2;
  slices.forEach(({ name, value }, ix) => {
    const part = sum ? value / sum : 0, color = colors.scale[ix % colors.scale.length];
    const next = angle + part * 2 * Math.PI, look = { fill: color, stroke: colors.back, 'stroke-width': 2 };
    const point = (at, far = radius) => [far * Math.cos(at), far * Math.sin(at)];
    const [[x1, y1], [x2, y2]] = [point(angle), point(next)];
    if (part > 0.9999) drawn.push(tag('circle', { cx: 0, cy: 0, r: radius, ...look }));
    else if (part) drawn.push(tag('path', { d: path`M0,0L${x1},${y1}A${radius},${radius} 0 ${part > 0.5 ? 1 : 0} 1 ${x2},${y2}Z`, ...look }));
    if (part >= 0.01) {
      const [x, y] = point((angle + next) / 2, radius * (part < 0.05 ? 0.85 : 0.72));
      drawn.push(words.draw(words.label(`${Math.round(part * 100)}%`), x, y, on(color, colors.text)));
    }
    const label = words.label(shows ? `${name} [${short(value)}]` : name, { room: 300 });
    rows.push({ label, color });
    angle = next;
  });
  legend(rows, radius + 28, 0, { words, colors, bounds }, drawn);
  return { inside: drawn, bounds };
}

/** Names with their colors, below each other around `y`. */
function legend(rows, x, y, { words, colors, bounds }, drawn) {
  const height = rows.reduce((sum, { label }) => sum + label.height + 6, 0);
  let at = y - height / 2;
  for (const { label, color } of rows) {
    drawn.push(tag('rect', { x, y: at + label.height / 2 - 8, width: 16, height: 16, rx: 2, fill: color }), words.draw(label, x + 24, at + label.height / 2, colors.text, 'start'));
    bounds.add(x, at, 24 + label.width, label.height + 6);
    at += label.height + 6;
  }
}

/** Round numbers between two others. */
export function ticks(from, to, count) {
  [from, to] = [Math.min(from, to), Math.max(from, to)];
  const span = to - from || 1, raw = span / count, power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].find(part => part * power >= raw * 0.999) * power;
  const all = [];
  for (let value = Math.ceil(from / step - 1e-9) * step; value <= to + step * 1e-6 && all.length < 100; value += step) all.push(Math.round(value / step) * step);
  return all;
}

export function xychart(source, { words, colors, settings }) {
  const series = [], x = {}, y = {};
  let sideways = false;
  const list = (text, number) => {
    const inside = /^\[([\s\S]*)\]$/.exec(text.trim());
    if (!inside) throw new Mistake('The values have to be between [ and ].', number);
    return inside[1].match(/"[^"]*"|[^,]+/g)?.map(unquoted).filter(part => part !== '') ?? [];
  };
  source.lines.forEach(({ text, number }, ix) => {
    const line = text.trim();
    let found;
    if (!ix) sideways = /\bhorizontal\b/.test(line);
    else if ((found = /^title\s+(.*)$/.exec(line))) source.title = unquoted(found[1]);
    else if ((found = /^([xy])-axis\s*(.*)$/.exec(line))) {
      const axis = found[1] === 'x' ? x : y;
      let rest = found[2];
      if ((found = new RegExp(`(?:^|\\s)(${NUMBER})\\s*-->\\s*(${NUMBER})$`).exec(rest))) [axis.from, axis.to, rest] = [Number(found[1]), Number(found[2]), rest.slice(0, found.index)];
      else if ((found = /\[[^\]]*\]$/.exec(rest))) [axis.names, rest] = [list(found[0], number), rest.slice(0, found.index)];
      if (rest.trim()) axis.title = unquoted(rest);
    } else if ((found = /^(line|bar)\s*("[^"]*"|[^[]*?)?\s*(\[.*\])$/.exec(line))) {
      const values = list(found[3], number).map(Number);
      if (!values.every(Number.isFinite)) throw new Mistake('All values have to be numbers.', number);
      series.push({ kind: found[1], name: unquoted(found[2] ?? ''), values });
    } else wrong('a chart', line, number);
  });
  const own = settings.xyChart ?? {};
  const [wide, high] = [Math.min(2000, own.width ?? 700), Math.min(2000, own.height ?? 420)];
  const count = Math.max(1, x.names?.length ?? 0, ...series.map(({ values }) => values.length));
  const all = series.flatMap(({ values }) => values);
  const bars = series.filter(({ kind }) => kind === 'bar').length;
  let from = y.from ?? Math.min(...(all.length ? all : [0])), to = y.to ?? Math.max(...(all.length ? all : [1]));
  if (y.from === undefined && bars && from > 0) from = 0;
  else if (y.from === undefined) from -= (to - from) * 0.05;
  if (from === to) to = from + 1;
  const names = x.names ?? Array.from({ length: count }, (_, ix) => short(x.from === undefined ? ix + 1 : count > 1 ? x.from + (x.to - x.from) * ix / (count - 1) : x.from));
  const marks = ticks(from, to, sideways ? 8 : 7);
  const nameLabels = names.map(name => words.label(name, { room: sideways ? 160 : Math.max(50, wide / count - 6), size: words.size * 0.9 }));
  const markLabels = marks.map(mark => words.label(short(mark), { size: words.size * 0.9 }));
  const [below, beside] = sideways ? [markLabels, nameLabels] : [nameLabels, markLabels];
  const left = Math.max(...beside.map(label => label.width)) + 12, right = wide, bottom = high, drawn = [];
  // Along the names, and along the values.
  const slot = (sideways ? high : wide - left) / count;
  const along = ix => (sideways ? 0 : left) + slot * (ix + 0.5);
  const value = number => { const part = (Math.min(Math.max(number, Math.min(from, to)), Math.max(from, to)) - from) / (to - from); return sideways ? left + part * (right - left) : bottom - part * high; };
  const line = (d, stroke, width = 1) => tag('path', { d, stroke, 'stroke-width': width, fill: 'none' });
  marks.forEach((mark, ix) => {
    const at = value(mark);
    drawn.push(line(sideways ? path`M${at},0V${bottom + 5}` : path`M${left - 5},${at}H${right}`, colors.grid));
    drawn.push(sideways ? words.draw(markLabels[ix], at, bottom + 8 + markLabels[ix].height / 2, colors.text) : words.draw(markLabels[ix], left - 9, at, colors.text, 'end'));
  });
  nameLabels.forEach((label, ix) => drawn.push(sideways ? words.draw(label, left - 9, along(ix), colors.text, 'end') : words.draw(label, along(ix), bottom + 8 + label.height / 2, colors.text)));
  const bounds = new Bounds().add(0, 0, right, bottom + 10 + Math.max(...below.map(label => label.height)));
  let bar = 0;
  const band = slot * 0.8 / Math.max(1, bars), zero = value(Math.min(Math.max(0, Math.min(from, to)), Math.max(from, to)));
  const palette = String(settings.themeVariables?.xyChart?.plotColorPalette ?? '').split(/,(?![^(]*\))/).map(part => part.trim()).filter(Boolean);
  const later = [];
  series.forEach(({ kind, values, name }, ix) => {
    const color = palette[ix] ?? colors.scale[ix % colors.scale.length];
    if (kind === 'bar') {
      values.forEach((number, at) => {
        const start = along(at) - slot * 0.4 + bar * band, end = value(number);
        const [a, b] = [Math.min(zero, end), Math.abs(end - zero)];
        drawn.push(tag('rect', sideways ? { x: a, y: start, width: b, height: band * 0.95, fill: color } : { x: start, y: a, width: band * 0.95, height: b, fill: color }));
      });
      bar++;
    } else {
      const points = values.map((number, at) => sideways ? [value(number), along(at)] : [along(at), value(number)]);
      if (points.length) later.push(line(points.map(([px, py], at) => `${at ? 'L' : 'M'}${short(px)},${short(py)}`).join(''), color, 2.2), points.length < 40 ? points.map(([cx, cy]) => tag('circle', { cx, cy, r: 3, fill: color })) : '');
    }
  });
  drawn.push(later, line(sideways ? path`M${left},0V${bottom}` : path`M${left},${bottom}H${right}`, colors.line, 1.4));
  const titleX = words.label((sideways ? y : x).title ?? '', { room: 600 }), titleY = words.label((sideways ? x : y).title ?? '', { room: high });
  if (titleX.width) {
    drawn.push(words.draw(titleX, (left + right) / 2, bounds.bottom + titleX.height / 2 + 4, colors.text));
    bounds.add(left, bounds.bottom, 1, titleX.height + 6);
  }
  if (titleY.width) {
    drawn.push(tag('g', { transform: `translate(${-titleY.height / 2 - 4},${bottom / 2}) rotate(-90)` }, words.draw(titleY, 0, 0, colors.text)));
    bounds.add(-titleY.height - 6, 0);
  }
  const named = series.map(({ name }, ix) => ({ name, ix })).filter(({ name }) => name);
  if (named.length) legend(named.map(({ name, ix }) => ({ label: words.label(name), color: palette[ix] ?? colors.scale[ix % colors.scale.length] })), right + 20, bottom / 2, { words, colors, bounds }, drawn);
  return { inside: drawn, bounds };
}

export function quadrant(source, { words, colors, settings }) {
  const names = ['', '', '', ''], points = [], x = [], y = [], classes = new Map();
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = /^([xy])-axis\s+(.*)$/.exec(line))) (found[1] === 'x' ? x : y).push(...found[2].split('-->').map(unquoted));
    else if ((found = /^quadrant-([1-4])\s+(.*)$/.exec(line))) names[found[1] - 1] = unquoted(found[2]);
    else if ((found = /^classDef\s+(\S+)\s+(.*)$/.exec(line))) classes.set(found[1], found[2]);
    else if ((found = new RegExp(`^(.+?)(?:::([\\w-]+))?\\s*:\\s*\\[\\s*(${NUMBER})\\s*,\\s*(${NUMBER})\\s*\\]\\s*(.*)$`).exec(line))) {
      const [a, b] = [Number(found[3]), Number(found[4])];
      if (![a, b].every(value => value >= 0 && value <= 1)) throw new Mistake('The place of a point is between 0 and 1.', number);
      const look = Object.fromEntries(`${classes.get(found[2]) ?? ''},${found[5]}`.split(',').map(part => part.split(':').map(own => own.trim())).filter(([key, value]) => key && value && /^[#\w.() %]+$/.test(value)));
      points.push({ name: unquoted(found[1]), a, b, look });
    } else wrong('a quadrant chart', line, number);
  }
  const size = Math.min(1200, settings.quadrantChart?.chartWidth ?? 500), half = size / 2;
  const bounds = new Bounds().add(0, 0, size, size), drawn = [];
  // The first one is at the top on the right, and the others follow to the left.
  [[1, 0], [0, 0], [0, 1], [1, 1]].forEach(([right, low], ix) => {
    const fill = [colors.fill, colors.second, colors.third, colors.second][ix];
    drawn.push(tag('rect', { x: right * half, y: low * half, width: half, height: half, fill, stroke: colors.groupStroke ?? colors.stroke }));
    const label = words.label(names[ix], { room: half - 30, size: words.size * 1.1 });
    drawn.push(words.draw(label, right * half + half / 2, points.length ? low * half + label.height / 2 + 8 : low * half + half / 2, colors.text));
  });
  drawn.push(tag('rect', { x: 0, y: 0, width: size, height: size, fill: 'none', stroke: colors.stroke, 'stroke-width': 1.6 }));
  for (const { name, a, b, look } of points) {
    const [cx, cy, r] = [a * size, size - b * size, Math.min(40, parseFloat(look.radius) || 5)];
    const label = words.label(name, { room: 200, size: words.size * 0.92 });
    drawn.push(tag('circle', { cx, cy, r, fill: look.color ?? colors.scale[0], stroke: look['stroke-color'], 'stroke-width': look['stroke-width'] }), words.draw(label, cx, cy + r + label.height / 2 + 1, colors.text));
    bounds.around(cx, cy + r + label.height / 2, label.width, label.height);
  }
  x.forEach((name, ix) => {
    const label = words.label(name, { room: half });
    drawn.push(words.draw(label, x.length > 1 ? half * ix + half / 2 : half / 2, size + label.height / 2 + 8, colors.text));
    bounds.add(0, size, 1, label.height + 12);
  });
  y.forEach((name, ix) => {
    const label = words.label(name, { room: half });
    drawn.push(tag('g', { transform: `translate(${-label.height / 2 - 8},${half * 1.5 - half * ix}) rotate(-90)` }, words.draw(label, 0, 0, colors.text)));
    bounds.add(-label.height - 12, 0);
  });
  return { inside: drawn, bounds };
}

export function radar(source, { words, colors }) {
  const axes = [], curves = [], set = { ticks: 5, graticule: 'circle', showLegend: true, min: 0 };
  let whole = '';
  const parts = [];
  for (const { text, number } of source.lines.slice(1)) {
    whole += `${whole ? ' ' : ''}${text.trim()}`;
    if ((whole.match(/\{/g)?.length ?? 0) > (whole.match(/\}/g)?.length ?? 0) || /,$/.test(whole)) continue;
    parts.push({ line: whole, number });
    whole = '';
  }
  for (const { line, number } of parts) {
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = /^axis\s+(.*)$/.exec(line))) for (const [, id, name] of found[1].matchAll(/([\w-]+)(?:\["([^"]*)"\])?/g)) axes.push({ id, name: name ?? id });
    else if ((found = /^curve\s+(.*)$/.exec(line))) {
      for (const [, id, name, values] of found[1].matchAll(/([\w-]+)(?:\["([^"]*)"\])?\s*\{([^}]*)\}/g)) {
        const list = values.split(',').map(part => part.split(':').map(own => own.trim()));
        curves.push({ name: name ?? id, values: list[0].length > 1 ? axes.map(axis => Number(list.find(([key]) => key === axis.id)?.[1] ?? 0)) : list.map(([value]) => Number(value)) });
        if (!curves.at(-1).values.every(Number.isFinite)) throw new Mistake('All values have to be numbers.', number);
      }
    } else if ((found = /^(ticks|max|min)\s+(.*)$/.exec(line))) {
      set[found[1]] = Number(found[2]);
      if (!Number.isFinite(set[found[1]])) throw new Mistake(`"${found[1]}" has to be a number.`, number);
    } else if ((found = /^(showLegend|graticule)\s+(.*)$/.exec(line))) set[found[1]] = found[1] === 'graticule' ? found[2] : found[2] !== 'false';
    else wrong('a radar chart', line, number);
  }
  if (!axes.length) throw new Mistake('A radar chart needs at least one "axis".');
  const radius = 190, most = set.max ?? Math.max(...curves.flatMap(({ values }) => values), set.min + 1);
  const point = (ix, value) => { const far = radius * Math.min(1, Math.max(0, (value - set.min) / (most - set.min))), angle = ix * 2 * Math.PI / axes.length - Math.PI / 2; return [far * Math.cos(angle), far * Math.sin(angle)]; };
  const ring = values => values.map((value, ix) => { const [x, y] = point(ix, value); return `${ix ? 'L' : 'M'}${short(x)},${short(y)}`; }).join('') + 'Z';
  const bounds = new Bounds().around(0, 0, 2 * radius, 2 * radius), drawn = [];
  for (let ix = 1; ix <= Math.min(20, set.ticks); ix++) {
    const look = { fill: 'none', stroke: colors.grid };
    drawn.push(set.graticule === 'polygon' ? tag('path', { d: ring(axes.map(() => set.min + (most - set.min) * ix / set.ticks)), ...look }) : tag('circle', { cx: 0, cy: 0, r: radius * ix / set.ticks, ...look }));
  }
  axes.forEach(({ name }, ix) => {
    const [x, y] = point(ix, most), label = words.label(name, { room: 160 });
    const [lx, ly] = [x * 1.05 + Math.sign(Math.round(x)) * label.width / 2, y * 1.05 + Math.sign(Math.round(y)) * label.height / 2];
    drawn.push(tag('path', { d: path`M0,0L${x},${y}`, stroke: colors.soft }), words.draw(label, lx, ly, colors.text));
    bounds.around(lx, ly, label.width, label.height);
  });
  curves.forEach(({ values }, ix) => drawn.push(tag('path', { d: ring(axes.map((_, at) => values[at] ?? set.min)), fill: colors.scale[ix % 12], 'fill-opacity': 0.3, stroke: colors.scale[ix % 12], 'stroke-width': 2 })));
  if (set.showLegend && curves.length) legend(curves.map(({ name }, ix) => ({ label: words.label(name), color: colors.scale[ix % 12] })), bounds.right + 24, -radius * 0.6, { words, colors, bounds }, drawn);
  return { inside: drawn, bounds };
}

export function sankey(source, { words, colors, settings }) {
  const nodes = new Map(), flows = [];
  const node = name => { if (!nodes.has(name)) nodes.set(name, { name, ins: [], outs: [], row: 0 }); return nodes.get(name); };
  for (const { text, number } of source.lines.slice(1)) {
    const fields = [...text.matchAll(/\s*(?:"((?:[^"]|"")*)"|([^,]*))\s*(?:,|$)/g)].map(([, quoted, plain]) => quoted?.replace(/""/g, '"') ?? plain.trim()).slice(0, 3);
    const value = Number(fields[2]);
    if (fields.length < 3 || !fields[0] || !fields[1] || !(value >= 0)) wrong('a Sankey diagram', text, number);
    const flow = { from: node(fields[0]), to: node(fields[1]), value };
    flow.from.outs.push(flow);
    flow.to.ins.push(flow);
    flows.push(flow);
  }
  const all = [...nodes.values()];
  // Far enough to the right of everything that flows in. Circles end after a while.
  for (let step = 0, moved = true; moved && step < all.length; step++) {
    moved = false;
    for (const { from, to } of flows) if (to.row <= from.row && from !== to) [to.row, moved] = [from.row + 1, true];
  }
  const last = Math.max(1, ...all.map(({ row }) => row)), own = settings.sankey ?? {};
  for (const one of all) if (!one.outs.length && own.nodeAlignment !== 'left') one.row = last;
  const [wide, high] = [Math.min(2000, own.width ?? 640), Math.min(2000, own.height ?? 420)];
  const rows = Array.from({ length: last + 1 }, (_, row) => all.filter(one => one.row === row));
  for (const one of all) one.value = Math.max(...[one.ins, one.outs].map(list => list.reduce((sum, { value }) => sum + value, 0)));
  const gap = 12, scale = Math.min(...rows.filter(row => row.length).map(row => (high - gap * (row.length - 1)) / (row.reduce((sum, { value }) => sum + value, 0) || 1)));
  for (const row of rows) {
    let y = (high - row.reduce((sum, { value }) => sum + value * scale, gap * (row.length - 1))) / 2;
    for (const one of row) {
      Object.assign(one, { y, height: Math.max(1, one.value * scale) });
      y += one.height + gap;
    }
  }
  // Move towards the middle of the others, and then apart again.
  for (let round = 0; round < 30; round++) {
    for (const row of round % 2 ? rows : [...rows].reverse()) {
      for (const one of row) {
        const near = round % 2 ? one.ins.map(({ from, value }) => [from, value]) : one.outs.map(({ to, value }) => [to, value]);
        const sum = near.reduce((all, [, value]) => all + value, 0);
        if (sum) one.y += (near.reduce((all, [other, value]) => all + (other.y + other.height / 2) * value, 0) / sum - one.height / 2 - one.y) * 0.7;
      }
      row.sort((a, b) => a.y - b.y);
      let least = 0;
      for (const one of row) { one.y = Math.max(one.y, least); least = one.y + one.height + gap; }
      let most = high;
      for (const one of [...row].reverse()) { one.y = Math.min(one.y, most - one.height); most = one.y - gap; }
    }
  }
  const bounds = new Bounds().add(0, 0, wide, high), drawn = [], bar = 10;
  const x = one => one.row * (wide - bar) / last;
  for (const one of all) {
    one.outs.sort((a, b) => a.to.y - b.to.y);
    one.ins.sort((a, b) => a.from.y - b.from.y);
    let y = one.y;
    for (const flow of one.outs) { flow.start = y + flow.value * scale / 2; y += flow.value * scale; }
    y = one.y;
    for (const flow of one.ins) { flow.end = y + flow.value * scale / 2; y += flow.value * scale; }
  }
  const color = one => colors.scale[all.indexOf(one) % 12];
  for (const flow of flows) {
    const [a, b] = [x(flow.from) + bar, x(flow.to)], middle = (a + b) / 2;
    const stroke = own.linkColor === 'target' ? color(flow.to) : /^#[\da-f]+$/i.test(own.linkColor ?? '') ? own.linkColor : color(flow.from);
    drawn.push(tag('path', { d: path`M${a},${flow.start}C${middle},${flow.start} ${middle},${flow.end} ${b},${flow.end}`, fill: 'none', stroke, 'stroke-width': Math.max(1, flow.value * scale), 'stroke-opacity': 0.45 }));
  }
  for (const one of all) {
    const label = words.label(own.showValues === false ? one.name : `${one.name} ${own.prefix ?? ''}${short(one.value)}${own.suffix ?? ''}`, { room: 200, size: words.size * 0.92 });
    const right = x(one) < wide / 2;
    drawn.push(tag('rect', { x: x(one), y: one.y, width: bar, height: one.height, fill: color(one) }), words.draw(label, right ? x(one) + bar + 6 : x(one) - 6, one.y + one.height / 2, colors.text, right ? 'start' : 'end'));
    bounds.add(right ? x(one) : x(one) - 6 - label.width, one.y + one.height / 2 - label.height / 2, label.width + bar + 6, label.height);
  }
  return { inside: drawn, bounds };
}

export function treemap(source, { words, colors, settings }) {
  const root = { children: [], deep: -1 }, open = [root];
  for (const { text, number } of source.lines.slice(1)) {
    if (/^\s*classDef\b/.test(text)) continue;
    const [, name, value] = /^\s*"([^"]*)"\s*(?::\s*([\d.,]+))?\s*(?::::\s*[\w-]+)?\s*$/.exec(text) ?? wrong('a treemap', text, number);
    const own = { name, value: value ? Number(value.replace(/,/g, '')) : 0, children: [], deep: depth(text) };
    while (open.at(-1).deep >= own.deep) open.pop();
    open.at(-1).children.push(own);
    open.push(own);
  }
  const sum = own => own.children.length ? own.value = own.children.reduce((all, child) => all + sum(child), 0) : own.value;
  sum(root);
  const bounds = new Bounds().add(0, 0, 900, 480), drawn = [];
  // Rows of boxes that are as close to squares as they can be.
  const fill = (own, x, y, width, height, level, color) => {
    const list = own.children.filter(({ value }) => value > 0).sort((a, b) => b.value - a.value);
    let left = own.value;
    while (list.length && width > 2 && height > 2) {
      const side = Math.min(width, height), scale = width * height / left;
      const worst = row => { const all = row.reduce((sum, { value }) => sum + value, 0) * scale, thick = all / side; return Math.max(...row.map(({ value }) => { const long = value * scale / thick; return Math.max(long / thick, thick / long); })); };
      const row = [list.shift()];
      while (list.length && worst([...row, list[0]]) <= worst(row)) row.push(list.shift());
      const all = row.reduce((sum, { value }) => sum + value, 0), thick = all * scale / side;
      let at = 0;
      for (const child of row) {
        const long = child.value / all * side;
        const [bx, by, bw, bh] = width >= height ? [x, y + at, thick, long] : [x + at, y, long, thick];
        const own = color ?? colors.scale[root.children.indexOf(child) % 12];
        box(child, bx + 2, by + 2, bw - 4, bh - 4, level, own);
        at += long;
      }
      left -= all;
      if (width >= height) [x, width] = [x + thick, width - thick]; else [y, height] = [y + thick, height - thick];
    }
  };
  const box = (own, x, y, width, height, level, color) => {
    if (width < 1 || height < 1) return;
    const group = own.children.length > 0;
    drawn.push(tag('rect', { x, y, width, height, rx: 2, fill: group ? mix(color, colors.back, 0.75) : faint(color, colors.back), stroke: color }));
    const value = settings.treemap?.showValues === false ? '' : own.value.toLocaleString('en-US');
    if (group) {
      const label = words.label(own.name, { bold: true, room: 1000 });
      if (label.width < width - 8 && height > 26) drawn.push(words.draw(label, x + 6, y + 12, colors.text, 'start'));
      fill(own, x + 2, y + 24, width - 4, height - 26, level + 1, color);
    } else {
      const label = words.label(`${own.name}${value ? `\n${value}` : ''}`, { room: Math.max(20, width - 8) });
      if (label.width < width && label.height < height) drawn.push(words.draw(label, x + width / 2, y + height / 2, on(faint(color, colors.back), colors.text)));
    }
  };
  fill(root, 0, 0, 900, 480, 0, null);
  return { inside: drawn, bounds };
}

export function packet(source, { words, colors, settings }) {
  const fields = [];
  let next = 0;
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = /^(?:(\d+)(?:\s*-\s*(\d+))?|\+(\d+))\s*:\s*"([^"]*)"$/.exec(line))) {
      const from = found[3] ? next : Number(found[1]), to = found[3] ? next + Number(found[3]) - 1 : Number(found[2] ?? found[1]);
      if (from !== next) throw new Mistake(`The next field has to begin at ${next}.`, number);
      if (to < from || to > 100_000) throw new Mistake('A field can\'t end before it begins.', number);
      fields.push({ from, to, name: found[4] });
      next = to + 1;
    } else wrong('a packet', line, number);
  }
  const own = settings.packet ?? {}, columns = Math.min(128, Math.max(1, own.bitsPerRow ?? 32)), wide = Math.min(60, own.bitWidth ?? 28), high = Math.min(100, own.rowHeight ?? 34), step = high + 22;
  const bounds = new Bounds().add(0, 0, columns * wide, 10), drawn = [];
  for (const { from, to, name } of fields) {
    for (let start = from; start <= to;) {
      const row = Math.floor(start / columns), end = Math.min(to, (row + 1) * columns - 1);
      const [x, y, width] = [start % columns * wide, row * step + 16, (end - start + 1) * wide];
      const small = text => words.label(text, { size: words.size * 0.72 });
      drawn.push(tag('rect', { x: x + 1, y, width: width - 2, height: high, fill: colors.fill, stroke: colors.stroke }), words.draw(words.label(name, { room: Math.max(20, width - 6) }), x + width / 2, y + high / 2, colors.onFill));
      if (own.showBits !== false) drawn.push(start === end ? words.draw(small(String(start)), x + width / 2, y - 7, colors.text) : words.draw(small(String(start)), x + 2, y - 7, colors.text, 'start') + words.draw(small(String(end)), x + width - 2, y - 7, colors.text, 'end'));
      bounds.add(x, y - 16, width, high + 20);
      start = end + 1;
    }
  }
  return { inside: drawn, bounds };
}
export { wrong };
