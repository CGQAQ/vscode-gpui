// Systems and what they are made of: C4 diagrams and architectures.
import { mix, on } from './colors.mjs';
import { picture } from './graph.mjs';
import { node } from './shapes.mjs';
import { Mistake } from './source.mjs';
import { Bounds, head, path, tag } from './svg.mjs';
import { wrong } from './charts.mjs';

/** `Name(a, "b, c", $d="e")` */
function call(line) {
  const [, name, inside] = /^(\w+)\s*\((.*)\)\s*\{?$/.exec(line) ?? [];
  if (!name) return null;
  const list = [], named = {};
  for (const [, key, quoted, plain] of inside.matchAll(/\s*(?:\$(\w+)\s*=\s*)?(?:"([^"]*)"|([^,"]*))\s*(?:,|$)/g)) {
    const value = quoted ?? plain.trim();
    if (key) named[key] = value;
    else if (quoted !== undefined || plain !== '') list.push(value);
  }
  return { name, list, named };
}

export function c4(source, { words, colors }) {
  const parts = [], groups = [], lines = [], looks = new Map(), open = [];
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if (line === '{') continue;
    else if (line === '}') { if (!open.pop()) throw new Mistake('There is nothing that "}" could close.', number); }
    else if ((found = call(line))) {
      const { name, list: [id, second, third, fourth], named } = found;
      if (/^(Update|Lay_|SHOW_|HIDE_)/.test(name)) {
        if (/^UpdateElementStyle$/.test(name)) looks.set(id, named);
      } else if (/^(Bi)?Rel(_\w+)?$/.test(name)) lines.push({ from: id, to: second, label: named.label ?? third, tech: named.techn ?? fourth, both: name.startsWith('Bi'), number });
      else if (/^RelIndex$/.test(name)) lines.push({ from: second, to: third, label: `${id}: ${fourth ?? ''}`, number });
      else if (/(_Boundary|^Boundary|^Deployment_Node|^Node(_[LR])?)$/.test(name)) {
        const group = { id, name: second ?? id, kind: named.type ?? third ?? { Enterprise_Boundary: 'Enterprise', System_Boundary: 'System', Container_Boundary: 'Container' }[name] ?? '', group: open.at(-1)?.id };
        groups.push(group);
        open.push(group);
      } else if ((found = /^(Person|System|Container|Component)(Db|Queue)?(_Ext)?$/.exec(name))) {
        const [, kind, form, other] = found, tech = /^Con|^Com/.test(kind);
        parts.push({ id, kind: `${other ? 'External ' : ''}${kind}`, person: kind === 'Person', form, other, name: second ?? id, tech: named.techn ?? (tech ? third : ''), about: named.descr ?? (tech ? fourth : third), group: open.at(-1)?.id });
      } else wrong('a C4 diagram', line, number);
    } else wrong('a C4 diagram', line, number);
  }
  const known = new Set([...parts, ...groups].map(({ id }) => id));
  for (const { from, to, number } of lines) for (const id of [from, to]) if (!known.has(id)) throw new Mistake(`There is no "${id}".`, number);
  const shade = colors.scale[0];
  const nodes = parts.map(part => {
    const look = looks.get(part.id) ?? {}, fill = look.bgColor ?? (part.other ? colors.grid : part.person ? mix(shade, '#000000', 0.35) : mix(shade, '#000000', 0.15));
    const label = words.label([`<i>«${part.kind.toLowerCase()}»</i>`, `<b>${part.name}</b>`, part.tech && `<i>[${part.tech}]</i>`, part.about && `\n${part.about}`].filter(Boolean).join('\n'), { room: 210 });
    const own = node(part.form === 'Db' ? 'cylinder' : part.form === 'Queue' ? 'h-cyl' : part.person ? 'person' : 'rounded', label, words, { fill, stroke: look.borderColor ?? mix(fill, colors.text, 0.35), color: look.fontColor ?? on(fill, colors.text) });
    return { id: part.id, group: part.group, node: own };
  });
  return picture(words, colors, {
    parts: nodes, between: 80, beside: 60,
    groups: groups.map(({ id, group, name, kind }) => ({ id, group, label: words.label(`<b>${name}</b>${kind ? `\n[${kind}]` : ''}`, { room: 400 }), fill: 'none', stroke: colors.soft, color: colors.title, dash: '7 5' })),
    lines: lines.map(({ from, to, label, tech, both }) => ({ from, to, label: words.label(`${label ?? ''}${tech ? `\n<i>[${tech}]</i>` : ''}`, { room: 180, size: words.size * 0.9 }), color: colors.line, end: 'arrow', start: both ? 'arrow' : null })),
  });
}

const SIDES = { L: [-1, 0], R: [1, 0], T: [0, -1], B: [0, 1] };
/** Small pictures for services, in a room of 48 by 48 around the middle. */
const ICONS = {
  cloud: 'M-14,10a9,9 0 0 1 -1,-18a12,12 0 0 1 23,-3a9,9 0 0 1 6,21Z',
  database: 'M-13,-11v22a13,5 0 0 0 26,0v-22M-13,-11a13,5 0 0 0 26,0a13,5 0 0 0 -26,0M-13,0a13,5 0 0 0 26,0',
  disk: 'M-15,-15h30v30h-30ZM-8,-2a8,8 0 1 0 16,0a8,8 0 1 0 -16,0M-1,-2a1,1 0 1 0 2,0a1,1 0 1 0 -2,0',
  internet: 'M-15,0a15,15 0 1 0 30,0a15,15 0 1 0 -30,0ZM-15,0h30M0,-15v30M0,-15q-13,15 0,30M0,-15q13,15 0,30',
  server: 'M-14,-15h28v9h-28ZM-14,-4h28v9h-28ZM-14,7h28v9h-28ZM8,-10.5h2M8,0.5h2M8,11.5h2',
  other: 'M-13,-13h26v26h-26ZM-5,-5h10v10h-10Z',
};

export function architecture(source, { words, colors }) {
  const all = new Map(), groups = new Map(), lines = [];
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = /^(group|service)\s+([\w-]+)\s*(?:\(([^)]*)\))?\s*(?:\["?([^\]"]*)"?\])?\s*(?:in\s+([\w-]+))?$/.exec(line))) {
      const own = { id: found[2], icon: found[3], name: found[4] ?? '', group: found[5] };
      if (own.group && !groups.has(own.group)) throw new Mistake(`There is no group "${own.group}" before this line.`, number);
      (found[1] === 'group' ? groups : all).set(own.id, own);
    } else if ((found = /^junction\s+([\w-]+)\s*(?:in\s+([\w-]+))?$/.exec(line))) all.set(found[1], { id: found[1], group: found[2], junction: true });
    else if ((found = /^([\w-]+)(?:\{group\})?\s*:\s*([LRTB])\s*(<?)(?:--|-\s*\[?"?([^\]"]*)"?\]?\s*-)(>?)\s*([LRTB])\s*:\s*([\w-]+)(?:\{group\})?$/.exec(line))) {
      const [, from, out, back, label, forward, into, to] = found;
      for (const id of [from, to]) if (!all.has(id)) throw new Mistake(`There is no service "${id}".`, number);
      lines.push({ from: all.get(from), to: all.get(to), out, into, back, forward, label });
    } else if (!/^align\b/.test(line)) wrong('an architecture', line, number);
  }
  // Each line says on which side the other one is.
  const taken = new Map(), key = (x, y) => `${x},${y}`;
  let next = 0;
  for (const first of all.values()) {
    if (first.at) continue;
    const queue = [first];
    first.at = [next, 0];
    taken.set(key(next, 0), first);
    while (queue.length) {
      const own = queue.shift();
      next = Math.max(next, own.at[0] + 1);
      for (const { from, to, out, into } of lines) {
        if (from !== own && to !== own) continue;
        const other = from === own ? to : from, [a, b] = from === own ? [SIDES[out], SIDES[into]] : [SIDES[into], SIDES[out]];
        if (other.at) continue;
        const step = [Math.sign(a[0] - b[0]), Math.sign(a[1] - b[1])];
        let [x, y] = [own.at[0] + step[0], own.at[1] + step[1]];
        while (taken.has(key(x, y))) [x, y] = [x + (step[0] || (step[1] ? 0 : 1)), y + step[1]];
        other.at = [x, y];
        taken.set(key(x, y), other);
        queue.push(other);
      }
    }
  }
  const inside = (part, id) => { for (let own = part; own?.group; own = groups.get(own.group)) if (own.group === id) return true; return false; };
  const wide = 170, high = 150, size = 64, bounds = new Bounds(), drawn = [], over = [];
  const place = ({ at: [x, y] }) => [x * wide, y * high];
  const levels = id => { let count = 0; for (const other of groups.values()) if (inside(other, id)) count = Math.max(count, 1 + levels(other.id)); return count; };
  for (const { id, name } of groups.values()) {
    const own = [...all.values()].filter(part => inside(part, id));
    if (!own.length) continue;
    const box = new Bounds(), room = 26 + levels(id) * 14;
    for (const part of own) { const [x, y] = place(part); box.add(x - size / 2 - room, y - size / 2 - room - 6, size + 2 * room, size + 2 * room + 28); }
    const label = words.label(name, { room: box.width });
    drawn.push(tag('rect', { x: box.left, y: box.top, width: box.width, height: box.height, rx: 4, fill: 'none', stroke: colors.soft, 'stroke-dasharray': '6 5' }), words.draw(label, box.left + 10, box.top + label.height / 2 + 4, colors.title, 'start'));
    bounds.add(box.left, box.top, box.width, box.height);
  }
  for (const { from, to, out, into, back, forward, label } of lines) {
    const end = (part, side) => { const [x, y] = place(part), far = part.junction ? 0 : size / 2; return [x + SIDES[side][0] * far, y + SIDES[side][1] * far]; };
    const [a, b] = [end(from, out), end(to, into)], first = SIDES[out][0] !== 0, last = SIDES[into][0] !== 0;
    const corner = first === last ? (first ? [[(a[0] + b[0]) / 2, a[1]], [(a[0] + b[0]) / 2, b[1]]] : [[a[0], (a[1] + b[1]) / 2], [b[0], (a[1] + b[1]) / 2]]) : [first ? [b[0], a[1]] : [a[0], b[1]]];
    const points = [a, ...corner, b];
    over.push(tag('path', { d: points.map(([x, y], ix) => ix ? path`L${x},${y}` : path`M${x},${y}`).join(''), fill: 'none', stroke: colors.line, 'stroke-width': 2 }));
    if (forward) over.push(head('arrow', b, points.at(-2), colors.line, colors.back)[0]);
    if (back) over.push(head('arrow', a, points[1], colors.line, colors.back)[0]);
    if (label) {
      const text = words.label(label, { size: words.size * 0.9 }), [x, y] = [(points[1][0] + points.at(-2)[0]) / 2, (points[1][1] + points.at(-2)[1]) / 2];
      over.push(tag('rect', { x: x - text.width / 2 - 2, y: y - text.height / 2, width: text.width + 4, height: text.height, fill: colors.back }), words.draw(text, x, y, colors.text));
    }
  }
  for (const part of all.values()) {
    const [x, y] = place(part);
    if (part.junction) {
      over.push(tag('circle', { cx: x, cy: y, r: 3, fill: colors.line }));
      bounds.around(x, y, 8, 8);
      continue;
    }
    const color = colors.scale[0], label = words.label(part.name, { room: wide - 20 });
    over.push(tag('rect', { x: x - size / 2, y: y - size / 2, width: size, height: size, rx: 6, fill: mix(color, '#000000', 0.25) }),
      tag('path', { transform: `translate(${x},${y})`, d: ICONS[part.icon] ?? ICONS.other, fill: 'none', stroke: '#ffffff', 'stroke-width': 2, 'stroke-linejoin': 'round', 'stroke-linecap': 'round' }),
      label.width ? tag('rect', { x: x - label.width / 2 - 3, y: y + size / 2 + 3, width: label.width + 6, height: label.height, fill: colors.back }) : '',
      words.draw(label, x, y + size / 2 + label.height / 2 + 3, colors.text));
    bounds.around(x, y, Math.max(size, label.width), size).add(x, y + size / 2, 1, label.height + 6);
  }
  return { inside: [...drawn, ...over], bounds };
}
