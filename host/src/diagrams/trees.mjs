// Mind maps, boards and blocks: parts whose place comes from the indentation.
import { mix, on } from './colors.mjs';
import { depth, loose, Mistake } from './source.mjs';
import { Bounds, head, leave, path, shorten, tag } from './svg.mjs';
import { node } from './shapes.mjs';
import { Looks } from './tables.mjs';
import { wrong } from './charts.mjs';

const BRACKETS = [['((', '))', 'circle'], ['))', '((', 'bang'], ['{{', '}}', 'hexagon'], [')', '(', 'cloud'], ['(', ')', 'rounded'], ['[', ']', 'rect']];

/** A name with brackets around its text. */
function named(line) {
  for (const [start, end, shape] of BRACKETS) {
    const at = line.indexOf(start);
    if (at < 0 || !line.endsWith(end) || line.length < at + start.length + end.length || (at && !/^[\w-]+$/.test(line.slice(0, at)))) continue;
    return { shape, name: line.slice(at + start.length, -end.length).replace(/^"([\s\S]*)"$/, '$1') };
  }
  return { shape: null, name: line };
}

export function mindmap(source, { words, colors }) {
  const open = [];
  let root = null;
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim(), deep = depth(text);
    if (/^::(icon|:)/.test(line) || /^:::/.test(line)) continue;
    const own = { ...named(line.replace(/\s*:::[\w -]+$/, '')), deep, children: [] };
    while (open.length && open.at(-1).deep >= deep) open.pop();
    if (!open.length) {
      if (root) throw new Mistake('A mind map has only one root.', number);
      root = own;
    } else open.at(-1).children.push(own);
    open.push(own);
  }
  if (!root) throw new Mistake('The mind map is empty.');
  const prepare = (own, level, color) => {
    const label = words.label(own.name, { room: 190, size: level ? words.size : words.size * 1.15, bold: !level });
    const fill = color ?? colors.scale[0];
    own.node = node(own.shape ?? (level ? 'plain' : 'circle'), label, words, { fill, stroke: fill, color: on(fill, colors.text) });
    own.color = fill;
    own.children.forEach((child, ix) => prepare(child, level + 1, color ? mix(color, colors.back, 0.12) : colors.scale[(ix + 1) % 12]));
    own.height = Math.max(own.node.height + 14, own.children.reduce((sum, child) => sum + child.height, 0));
  };
  prepare(root, 0, null);
  // Half of the branches go to each side.
  const sides = [[], []], sums = [0, 0];
  for (const child of root.children) {
    const side = sums[0] <= sums[1] ? 0 : 1;
    sides[side].push(child);
    sums[side] += child.height;
  }
  const bounds = new Bounds(), lines = [], nodes = [];
  const place = (own, x, y, way, level) => {
    Object.assign(own, { x, y });
    bounds.around(x, y, own.node.width, own.node.height);
    nodes.push(own.node.draw(x, y));
    const spread = (children, way) => {
      let top = y - children.reduce((sum, child) => sum + child.height, 0) / 2;
      for (const child of children) {
        const at = [x + way * (own.node.width / 2 + 46 + child.node.width / 2), top + child.height / 2];
        const [a, b] = [x + way * own.node.width / 2 * (level ? 1 : 0.6), at[0] - way * child.node.width / 2], middle = (a + b) / 2;
        lines.push(tag('path', { d: path`M${a},${y}C${middle},${y} ${middle},${at[1]} ${b},${at[1]}`, fill: 'none', stroke: child.color, 'stroke-width': Math.max(2, 7 - level * 2) }));
        place(child, ...at, way, level + 1);
        top += child.height;
      }
    };
    if (level) spread(own.children, way);
    else sides.forEach((side, ix) => spread(side, ix ? -1 : 1));
  };
  place(root, 0, 0, 1, 0);
  return { inside: [...lines, ...nodes], bounds };
}

export function kanban(source, { words, colors, settings }) {
  const columns = [];
  let least = null;
  for (const { text } of source.lines.slice(1)) {
    const deep = depth(text), [, line, more] = /^\s*(.*?)(?:@\{([\s\S]*)\})?\s*$/.exec(text);
    least ??= deep;
    const own = { ...named(line.trim()), more: more ? loose(`{${more}}`) : {} };
    if (deep <= least) columns.push({ ...own, cards: [] });
    else columns.at(-1).cards.push(own);
  }
  const wide = Math.min(500, settings.kanban?.sectionWidth ?? 200), bounds = new Bounds(), drawn = [];
  const heights = [];
  const cards = columns.map(({ name, cards }, ix) => {
    const x = ix * (wide + 12), title = words.label(name, { bold: true, room: wide - 20 });
    let y = title.height + 18;
    const own = cards.map(({ name, more }) => {
      const label = words.label(name, { room: wide - 36 });
      const small = [more.ticket, more.assigned].map(value => value && typeof value !== 'object' ? words.label(String(value), { size: words.size * 0.85, room: wide }) : null);
      const height = label.height + 18 + (small.some(Boolean) ? 20 : 0), from = y;
      y += height + 8;
      const mark = { 'very high': '#d33', high: '#e80', low: '#48c', 'very low': '#8ac' }[String(more.priority ?? '').toLowerCase()];
      return [tag('rect', { x: x + 8, y: from, width: wide - 16, height, rx: 4, fill: colors.fill, stroke: colors.stroke }), mark ? tag('rect', { x: x + 9, y: from + 3, width: 3, height: height - 6, fill: mark }) : '',
        words.draw(label, x + 18, from + 8 + label.height / 2, colors.onFill, 'start'), small[0] ? words.draw(small[0], x + 18, from + height - 13, colors.scale[0], 'start') : '', small[1] ? words.draw(small[1], x + wide - 16, from + height - 13, colors.onFill, 'end') : ''];
    });
    heights.push(y + 4);
    return [words.draw(title, x + wide / 2, title.height / 2 + 9, colors.title), own];
  });
  const height = Math.max(60, ...heights);
  columns.forEach((_, ix) => {
    const x = ix * (wide + 12), color = colors.scale[ix % 12];
    drawn.push(tag('rect', { x, y: 0, width: wide, height, rx: 5, fill: color, 'fill-opacity': 0.18, stroke: color }));
    bounds.add(x, 0, wide, height);
  });
  return { inside: [...drawn, ...cards.flat(3)], bounds };
}

const SHAPES = [['(((', ')))', 'doublecircle'], ['((', '))', 'circle'], ['([', '])', 'stadium'], ['[[', ']]', 'subroutine'], ['[(', ')]', 'cylinder'], ['{{', '}}', 'hexagon'], ['[/', '/]', 'lean-r'], ['[\\', '\\]', 'lean-l'], ['[/', '\\]', 'trap-b'], ['[\\', '/]', 'trap-t'], ['(', ')', 'rounded'], ['[', ']', 'rect'], ['{', '}', 'diamond'], ['>', ']', 'odd']];

export function block(source, { words, colors }) {
  const root = { children: [], columns: 0 }, open = [root], all = new Map(), lines = [], looks = new Looks();
  let count = 0;
  const add = (own, number) => {
    const known = own.id !== undefined && all.get(own.id);
    if (known) {
      if (own.name !== undefined) Object.assign(known, { name: own.name, shape: own.shape });
      return known;
    }
    if (++count > 2000) throw new Mistake('There are too many blocks.', number);
    open.at(-1).children.push(own);
    if (own.id !== undefined) all.set(own.id, own);
    return own;
  };
  /** One block at the start of a text, and what comes after it. */
  const take = (text, number) => {
    let [, id] = /^([\p{L}\p{N}_.-]+?)(?=$|\s|:\d|[[({>]|<\[|--|==)/u.exec(text) ?? wrong('a block diagram', text, number);
    let rest = text.slice(id.length), found;
    const own = { id, span: 1 };
    if ((found = /^<\["([^"]*)"\]>\((\w+)(?:\s*,\s*\w+)?\)/.exec(rest))) {
      Object.assign(own, { name: found[1].replace(/&nbsp;/g, ' '), shape: 'arrow', way: found[2] });
      rest = rest.slice(found[0].length);
    } else for (const [start, end, shape] of SHAPES) {
      const stop = rest.startsWith(`${start}"`) ? rest.indexOf(`"${end}`, start.length + 1) : rest.startsWith(start) ? rest.indexOf(end, start.length) : -1;
      if (stop < 0) continue;
      const quoted = rest[start.length] === '"';
      Object.assign(own, { name: rest.slice(start.length + (quoted ? 1 : 0), stop), shape });
      rest = rest.slice(stop + end.length + (quoted ? 1 : 0));
      break;
    }
    if ((found = /^:(\d+)/.exec(rest))) [own.span, rest] = [Math.max(1, Number(found[1])), rest.slice(found[0].length)];
    return [own, rest.trim()];
  };
  for (const { text, number } of [{ text: source.lines[0].text.replace(/^\s*block(-beta)?\b/, ''), number: source.lines[0].number }, ...source.lines.slice(1)]) {
    let line = text.trim(), found;
    if (!line) continue;
    if ((found = /^columns\s+(auto|\d+)$/.exec(line))) open.at(-1).columns = found[1] === 'auto' ? 0 : Math.max(1, Number(found[1]));
    else if ((found = /^block(?::([\w-]+))?(?::(\d+))?(?:\s*\["?([^"\]]*)"?\])?$/.exec(line))) open.push(add({ id: found[1] ?? `block ${count}`, span: Number(found[2] ?? 1), children: [], columns: 0, group: true, name: found[3] ?? '' }, number));
    else if (/^end$/.test(line)) { if (open.length < 2) throw new Mistake('There is nothing that "end" could close.', number); open.pop(); }
    else if (looks.read(line)) continue;
    else while (line) {
      if ((found = /^space(?::(\d+))?(?=\s|$)/.exec(line))) {
        add({ span: Number(found[1] ?? 1), space: true }, number);
        line = line.slice(found[0].length).trim();
        continue;
      }
      const [own, rest] = take(line, number);
      let from = add(own, number);
      line = rest;
      while ((found = /^(<?)(?:(--|==|-\.)\s*"?([^"|>]*?)"?\s*(?=--|==|\.-))?(--+|==+|-\.+-|\.-)([->=xo]?)\s*(?:\|"?([^|"]*)"?\|)?\s*/.exec(line))) {
        const [to, after] = take(line.slice(found[0].length), number);
        const next = add(to, number);
        lines.push({ from, to: next, label: found[6] ?? found[3], start: found[1] ? 'arrow' : null, end: found[5] === '>' ? 'arrow' : { x: 'cross', o: 'circle' }[found[5]], dash: found[4].includes('.') ? '3 3' : null, thick: found[4][0] === '=' ? 3 : 1.4 });
        [from, line] = [next, after];
      }
    }
  }
  if (open.length > 1) throw new Mistake('A "block" has no "end".');
  // All columns of a block are equally wide, and so are all blocks beside each other high.
  const size = own => {
    if (own.space) return [0, 0];
    if (!own.group && own !== root) {
      const look = looks.get(own.id, colors);
      own.label = words.label(own.name ?? own.id);
      const shape = own.shape === 'arrow' ? 'rect' : own.shape ?? 'rect', made = node(shape, own.label, words, look);
      return own.made = [made.width + (own.shape === 'arrow' ? 40 : 0), made.height + (own.shape === 'arrow' && /up|down/.test(own.way) ? 24 : 0)];
    }
    const columns = own.columns || Math.max(1, own.children.reduce((sum, { span }) => sum + span, 0));
    let [column, row] = [0, 0], wide = 0;
    const highs = [];
    for (const child of own.children) {
      child.span = Math.min(child.span, columns);
      if (column + child.span > columns) [column, row] = [0, row + 1];
      const [width, height] = size(child);
      [child.column, child.row] = [column, row];
      wide = Math.max(wide, (width - (child.span - 1) * 10) / child.span);
      highs[row] = Math.max(highs[row] ?? 0, height);
      column += child.span;
    }
    const top = own.name ? 26 : 0;
    Object.assign(own, { count: columns, wide, highs: highs.map(high => high || 40), top });
    const inset = own === root ? 0 : 20;
    return [columns * (wide + 10) - 10 + inset, own.highs.reduce((sum, high) => sum + high + 10, -10) + inset + top];
  };
  const [width, height] = size(root), drawn = [], bounds = new Bounds().add(0, 0, width, height);
  const put = (own, x, y, w, h) => {
    Object.assign(own, { x: x + w / 2, y: y + h / 2, w, h });
    const look = own.id !== undefined ? looks.get(own.id, own.group ? { ...colors, fill: colors.groupFill, stroke: colors.groupStroke } : colors) : null;
    if (own.group) drawn.push(tag('rect', { x, y, width: w, height: h, rx: 3, fill: look.fill, stroke: look.stroke, 'stroke-width': look.thick ?? 1.2 }), own.name ? words.draw(words.label(own.name), own.x, y + 16, colors.title) : '');
    else if (own !== root) {
      drawn.push(stretched(own, words, look));
      return;
    }
    const inset = own === root ? 0 : 10, wide = (w - 2 * inset + 10) / own.count - 10, extra = (h - 2 * inset - own.top - own.highs.reduce((sum, high) => sum + high + 10, -10)) / own.highs.length;
    const tops = own.highs.reduce((list, high) => [...list, list.at(-1) + high + 10 + extra], [y + inset + own.top]);
    for (const child of own.children) if (!child.space) put(child, x + inset + child.column * (wide + 10), tops[child.row], child.span * (wide + 10) - 10, own.highs[child.row] + extra);
  };
  put(root, 0, 0, width, height);
  for (const { from, to, label, start, end, dash, thick } of lines) {
    const outline = ({ w, h }) => [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]];
    if (from === to) continue;
    const points = [leave([from.x, from.y], outline(from), [to.x, to.y]), leave([to.x, to.y], outline(to), [from.x, from.y])];
    const [tip, cut] = head(end, points[1], points[0], colors.line, colors.back, thick), [tail] = head(start, points[0], points[1], colors.line, colors.back, thick);
    const [a, b] = shorten(points, cut);
    drawn.push(tag('path', { d: path`M${a[0]},${a[1]}L${b[0]},${b[1]}`, stroke: colors.line, 'stroke-width': thick, 'stroke-dasharray': dash }), tip, tail);
    if (label?.trim()) {
      const text = words.label(label), [x, y] = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
      drawn.push(tag('rect', { x: x - text.width / 2 - 2, y: y - text.height / 2, width: text.width + 4, height: text.height, fill: colors.label }), words.draw(text, x, y, colors.text));
    }
  }
  return { inside: drawn, bounds };
}

/** A block that fills its place. */
function stretched(own, words, look) {
  const { x, y, label, shape } = own;
  let { w, h } = own;
  if (shape === 'arrow') {
    // An arrow keeps its form, however wide its place is.
    if (own.way === 'up' || own.way === 'down') w = Math.min(w, Math.max(80, label.width + 60)); else h = Math.min(h, label.height + 40);
    const d = { right: path`M${x - w / 2},${y - h / 4}H${x + w / 2 - 14}V${y - h / 2}L${x + w / 2},${y}L${x + w / 2 - 14},${y + h / 2}V${y + h / 4}H${x - w / 2}Z`, left: path`M${x + w / 2},${y - h / 4}H${x - w / 2 + 14}V${y - h / 2}L${x - w / 2},${y}L${x - w / 2 + 14},${y + h / 2}V${y + h / 4}H${x + w / 2}Z`,
      up: path`M${x - w / 4},${y + h / 2}V${y - h / 2 + 14}H${x - w / 2}L${x},${y - h / 2}L${x + w / 2},${y - h / 2 + 14}H${x + w / 4}V${y + h / 2}Z`, down: path`M${x - w / 4},${y - h / 2}V${y + h / 2 - 14}H${x - w / 2}L${x},${y + h / 2}L${x + w / 2},${y + h / 2 - 14}H${x + w / 4}V${y - h / 2}Z` };
    const both = path`M${x - w / 2},${y}l14,${-h / 2}v${h / 4}H${x + w / 2 - 14}v${-h / 4}l14,${h / 2}l-14,${h / 2}v${-h / 4}H${x - w / 2 + 14}v${h / 4}Z`;
    return tag('path', { d: d[own.way] ?? both, fill: look.fill, stroke: look.stroke, 'stroke-width': look.thick ?? 1.2 }) + words.draw(label, x, y, look.color);
  }
  if (!shape || shape === 'rect' || shape === 'rounded' || shape === 'stadium') {
    return tag('rect', { x: x - w / 2, y: y - h / 2, width: w, height: h, rx: shape === 'stadium' ? h / 2 : shape === 'rounded' ? 7 : 2, fill: look.fill, stroke: look.stroke, 'stroke-width': look.thick ?? 1.2, 'stroke-dasharray': look.dash }) + words.draw(label, x, y, look.color);
  }
  return node(shape, label, words, look).draw(x, y);
}
