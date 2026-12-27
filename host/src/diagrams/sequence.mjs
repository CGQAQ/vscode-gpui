// Sequence diagrams: `Alice->>Bob: Hello`.
import { parse } from './colors.mjs';
import { Mistake } from './source.mjs';
import { Bounds, head, path, tag } from './svg.mjs';

const ARROW = /^(.*?)\s*(<<-->>|<<->>|-->>|->>|-->|->|--x|-x|--\)|-\))\s*([+-]?)\s*([^:]+?)\s*:\s*(.*)$/;
const BLOCKS = { loop: 'loop', alt: 'alt', opt: 'opt', par: 'par', par_over: 'par', critical: 'critical', break: 'break', rect: 'rect' };
const NEXT = { else: 'alt', and: 'par', option: 'critical' };

function read(lines) {
  const people = new Map(), steps = [], open = [], boxes = [];
  let box = null, numbers = null;
  const person = (id, line, at) => {
    if (!id) throw new Mistake('A name is missing.', line);
    if (!people.has(id)) people.set(id, { id, name: id, kind: 'participant', box, made: at });
    return people.get(id);
  };
  for (const { text, number } of lines.slice(1)) {
    for (const part of text.split(/;(?![^#&]*$)|;\s*$/)) {
      const line = part.trim();
      let found;
      if (!line) continue;
      if ((found = /^(create\s+)?(participant|actor)\s+(.+?)(?:\s*@\{([\s\S]*)\})?(?:\s+as\s+(.+))?$/i.exec(line))) {
        const [, made, kind, id, details, name] = found;
        const own = person(id.trim(), number);
        own.kind = /"?type"?\s*:\s*"?([\w-]+)/.exec(details ?? '')?.[1] ?? kind.toLowerCase();
        own.name = name ?? /"?alias"?\s*:\s*"([^"]*)"/.exec(details ?? '')?.[1] ?? own.name;
        if (made) steps.push({ kind: 'create', who: own });
      } else if ((found = /^destroy\s+(.+)$/i.exec(line))) steps.push({ kind: 'destroy', who: person(found[1], number) });
      else if ((found = /^(activate|deactivate)\s+(.+)$/i.exec(line))) steps.push({ kind: found[1].toLowerCase(), who: person(found[2], number), number });
      else if ((found = /^note\s+(left of|right of|over)\s+([^:]+?)\s*:\s*(.*)$/i.exec(line))) {
        steps.push({ kind: 'note', side: found[1].toLowerCase().split(' ')[0], who: found[2].split(',').map(id => person(id.trim(), number)), text: found[3] });
      } else if ((found = /^autonumber(?:\s+(off)|\s+(\d+)(?:\s+(\d+))?)?$/i.exec(line))) {
        numbers = found[1] ? null : { next: Number(found[2] ?? 1), step: Number(found[3] ?? 1) };
        steps.push({ kind: 'numbers', numbers });
      } else if ((found = /^box\s*(.*)$/i.exec(line))) {
        const [, color, name] = /^((?:rgba?|hsla?)\([^)]*\)|\S+)?\s*(.*)$/.exec(found[1]);
        const known = color && (parse(color) || /^transparent$/i.test(color));
        boxes.push(box = { color: known ? color : null, name: known ? name : found[1] });
        open.push({ kind: 'box' });
      } else if ((found = /^(loop|alt|opt|par_over|par|critical|break|rect)(?:\s+(.*))?$/i.exec(line))) {
        const block = { kind: 'start', name: BLOCKS[found[1].toLowerCase()], text: found[2] ?? '', number };
        open.push(block);
        steps.push(block);
      } else if ((found = /^(else|and|option)(?:\s+(.*))?$/i.exec(line))) {
        const block = open.at(-1);
        if (block?.name !== NEXT[found[1].toLowerCase()]) throw new Mistake(`"${found[1]}" belongs into "${NEXT[found[1].toLowerCase()]}".`, number);
        steps.push({ kind: 'next', block, text: found[2] ?? '' });
      } else if (/^end$/i.test(line)) {
        const block = open.pop();
        if (!block) throw new Mistake('There is nothing that "end" could close.', number);
        if (block.kind === 'box') box = null;
        else steps.push({ kind: 'end', block });
      } else if ((found = ARROW.exec(line))) {
        const [, from, arrow, sign, to, message] = found;
        steps.push({ kind: 'message', from: person(from, number), to: person(to, number), arrow, sign, text: message, number });
      } else if (!/^(links?|properties|details|title)\b/i.test(line)) {
        throw new Mistake(`This is no step of a sequence: "${line.slice(0, 50)}"`, number);
      }
    }
  }
  if (open.length) throw new Mistake(`"${open.at(-1).name ?? 'box'}" has no "end".`, open.at(-1).number);
  return { people: [...people.values()], steps, boxes };
}

export function sequence(source, { words, colors, settings }) {
  const title = /^\s*title:?\s+(.+)$/i;
  for (const line of source.lines) source.title ||= title.exec(line.text)?.[1] ?? '';
  const { people, steps, boxes } = read(source.lines);
  const own = settings.sequence ?? {};
  const bounds = new Bounds();
  if (!people.length) return { inside: '', bounds: bounds.add(0, 0, 10, 10) };
  const mirror = own.mirrorActors !== false;
  const wrap = own.wrap || settings.wrap;
  const least = Math.min(400, own.width ?? 120), beside = Math.min(300, own.actorMargin ?? 40);
  const text = (value, room = 600) => {
    const always = /^\s*wrap:/.test(value), never = /^\s*nowrap:/.test(value);
    return words.label(value.replace(/^\s*(no)?wrap:/, ''), { room: always || (wrap && !never) ? 200 : room });
  };
  const figure = person => person.kind !== 'participant';
  people.forEach((person, index) => {
    person.index = index;
    person.label = words.label(person.name, { room: 190, bold: false });
    person.width = Math.max(figure(person) ? 60 : least, person.label.width + 24);
    person.height = figure(person) ? person.label.height + 46 : Math.max(48, person.label.height + 24);
    person.bars = [];
  });
  const tall = Math.max(...people.map(person => person.height));

  // The room between two people is as wide as what is written there.
  const gaps = people.map((person, ix) => ix ? (people[ix - 1].width + person.width) / 2 + beside : 0);
  const needs = [];
  let before = 0, after = 0;
  for (const step of steps) {
    if (step.kind === 'message') {
      step.label = text(step.text);
      const [a, b] = [step.from.index, step.to.index].sort((x, y) => x - y);
      if (a !== b) needs.push([a, b, step.label.width + 28]);
      else if (a + 1 < people.length) needs.push([a, a + 1, Math.max(step.label.width / 2 + 20, 60) + 20]);
      else after = Math.max(after, step.label.width / 2, 60);
      if (a === b && a) needs.push([a - 1, a, step.label.width / 2 + 20]);
      if (a === b && !a) before = Math.max(before, step.label.width / 2);
    } else if (step.kind === 'note') {
      step.label = text(step.text, 220);
      const [a, b] = [Math.min(...step.who.map(({ index }) => index)), Math.max(...step.who.map(({ index }) => index))];
      const width = Math.max(step.label.width + 24, step.side === 'over' && a === b ? 100 : 60);
      step.width = width;
      if (step.side === 'over' && a !== b) needs.push([a, b, width - 40]);
      else if (step.side === 'over') {
        if (a) needs.push([a - 1, a, width / 2 + 16]); else before = Math.max(before, width / 2);
        if (a + 1 < people.length) needs.push([a, a + 1, width / 2 + 16]); else after = Math.max(after, width / 2);
      } else if (step.side === 'right') { if (b + 1 < people.length) needs.push([b, b + 1, width + 24]); else after = Math.max(after, width + 12); }
      else if (a) needs.push([a - 1, a, width + 24]); else before = Math.max(before, width + 12);
    }
  }
  for (const [a, b, width] of needs.sort((x, y) => x[1] - x[0] - (y[1] - y[0]))) {
    let sum = 0;
    for (let ix = a + 1; ix <= b; ix++) sum += gaps[ix];
    for (let ix = a + 1; ix <= b; ix++) if (width > sum) gaps[ix] += (width - sum) / (b - a);
  }
  let x = 0;
  people.forEach((person, ix) => person.x = x += gaps[ix]);

  const boxed = boxes.some(({ name }) => name) ? words.size * 1.5 + 6 : 0;
  const top = boxes.length ? boxed + 8 : 0;
  let y = top + tall + 12;
  const back = [], frames = [], over = [], open = [];
  let numbers = null;
  const edge = (person, side, at = y) => {
    const bar = person.bars.filter(bar => bar.from <= at && bar.to === undefined).length;
    return person.x + (bar ? (bar - 1) * 4 + side * 5 : 0);
  };
  const reach = (from, to) => {
    for (const block of open) {
      block.left = Math.min(block.left, from);
      block.right = Math.max(block.right, to);
    }
  };
  let made = null;
  for (const step of steps) {
    switch (step.kind) {
      case 'numbers': numbers = step.numbers && { ...step.numbers }; break;
      case 'create': made = step.who; break;
      case 'destroy': step.who.gone = 'soon'; break;
      case 'activate': step.who.bars.push({ from: y, deep: step.who.bars.filter(bar => bar.to === undefined).length }); break;
      case 'deactivate': {
        const bar = step.who.bars.findLast(bar => bar.to === undefined);
        if (!bar) throw new Mistake(`"${step.who.name}" isn't active here.`, step.number);
        bar.to = Math.max(y, bar.from + 12);
        break;
      }
      case 'message': {
        const { from, to, label, arrow, sign } = step;
        y += label.height + 12;
        if (made === to) y += to.height / 2;
        const dashed = arrow.startsWith('--') || arrow.startsWith('<<--');
        const end = arrow.endsWith('>>') ? 'arrow' : arrow.endsWith('x') ? 'cross' : arrow.endsWith(')') ? 'open' : null;
        if (sign === '+') to.bars.push({ from: y, deep: to.bars.filter(bar => bar.to === undefined).length });
        const count = numbers ? tag('g', {}, tag('circle', { cx: edge(from, from.index <= to.index ? 1 : -1), cy: y, r: 9, fill: colors.line }), words.draw(words.label(String(numbers.next), { size: 11 }), edge(from, from.index <= to.index ? 1 : -1), y, colors.back)) : '';
        if (numbers) numbers.next += numbers.step;
        const line = (points, d) => {
          const [ending, cut] = head(end, points.at(-1), points.at(-2), colors.line, colors.back);
          const [starting] = head(arrow.startsWith('<<') ? 'arrow' : null, points[0], points[1], colors.line, colors.back);
          over.push(tag('path', { d: d(cut), fill: 'none', stroke: colors.line, 'stroke-width': 1.4, 'stroke-dasharray': dashed ? '4 4' : null }), starting, ending, count);
        };
        if (from === to) {
          const start = edge(from, 1), wide = 46;
          over.push(words.draw(label, from.x, y - label.height / 2 - 3, colors.text));
          line([[start + wide, y + 24], [start, y + 24]], cut => path`M${start},${y}C${start + wide * 1.2},${y - 4} ${start + wide * 1.2},${y + 28} ${start + cut},${y + 24}`);
          reach(Math.min(from.x - label.width / 2, from.x), Math.max(from.x + label.width / 2, start + wide));
          y += 26;
        } else {
          const way = Math.sign(to.x - from.x);
          const start = edge(from, way), stop = made === to ? to.x - way * to.width / 2 : edge(to, -way);
          over.push(words.draw(label, (start + stop) / 2, y - label.height / 2 - 3, colors.text));
          line([[start, y], [stop, y]], cut => path`M${start},${y}H${stop - way * cut}`);
          const middle = (start + stop) / 2;
          reach(Math.min(start, stop, middle - label.width / 2), Math.max(start, stop, middle + label.width / 2));
        }
        if (made === to) {
          to.start = y - to.height / 2;
          y += to.height / 2;
          made = null;
        }
        for (const person of [from, to]) if (person.gone === 'soon') person.gone = y;
        if (sign === '-') {
          const bar = from.bars.findLast(bar => bar.to === undefined);
          if (!bar) throw new Mistake(`"${from.name}" isn't active here.`, step.number);
          bar.to = y;
        }
        y += 8;
        break;
      }
      case 'note': {
        const { label, side, who } = step;
        const xs = who.map(person => person.x), height = label.height + 14;
        let width = step.width, left;
        if (side === 'over') {
          const [a, b] = [Math.min(...xs), Math.max(...xs)];
          if (b > a) width = Math.max(width, b - a + 50);
          left = (a + b) / 2 - width / 2;
        } else left = side === 'right' ? xs[0] + 12 : xs[0] - 12 - width;
        y += 10;
        over.push(tag('rect', { x: left, y, width, height, fill: colors.note, stroke: colors.noteStroke }), words.draw(label, left + width / 2, y + height / 2, colors.onNote));
        reach(left, left + width);
        bounds.add(left, y, width, height);
        y += height + 4;
        break;
      }
      case 'start': {
        y += 10;
        Object.assign(step, { top: y, left: Infinity, right: -Infinity, cuts: [], place: frames.push(null) - 1 });
        step.label = text(step.name === 'rect' ? '' : step.text && `[${step.text}]`, 300);
        open.push(step);
        y += step.name === 'rect' ? 2 : Math.max(24, step.label.height + 8);
        break;
      }
      case 'next':
        y += 10;
        step.label = text(step.text && `[${step.text}]`, 300);
        step.block.cuts.push({ y, label: step.label });
        y += step.label.height + 6;
        break;
      case 'end': {
        const { block } = step;
        open.pop();
        y += 10;
        // A frame reaches a bit further than those in it.
        if (block.left === Infinity) [block.left, block.right] = [people[0].x - 40, people.at(-1).x + 40];
        const need = Math.max(block.label.width, ...block.cuts.map(({ label }) => label.width)) + (block.name === 'rect' ? 0 : 100);
        const left = block.left - 14, right = Math.max(block.right + 14, left + need);
        reach(left, right);
        bounds.add(left, block.top, right - left, y - block.top);
        frames[block.place] = block.name === 'rect'
          ? tag('rect', { x: left, y: block.top, width: right - left, height: y - block.top, fill: parse(block.text.trim()) ? block.text.trim() : colors.third })
          : tag('g', {},
            tag('rect', { x: left, y: block.top, width: right - left, height: y - block.top, fill: 'none', stroke: colors.groupStroke ?? colors.stroke, 'stroke-width': 1.4, 'stroke-dasharray': '3 3' }),
            block.cuts.map(({ y: at, label }) => tag('path', { d: path`M${left},${at}H${right}`, stroke: colors.groupStroke ?? colors.stroke, 'stroke-width': 1.2, 'stroke-dasharray': '3 3' }) + words.draw(label, (left + right) / 2, at + label.height / 2 + 4, colors.text)),
            tag('path', { d: path`M${left},${block.top}h54v14l-8,8h-46Z`, fill: colors.fill, stroke: colors.stroke }),
            words.draw(words.label(block.name, { bold: true }), left + 26, block.top + 11, colors.onFill),
            words.draw(block.label, (left + 54 + right) / 2, block.top + block.label.height / 2 + 4, colors.text));
        y += 4;
        break;
      }
    }
  }
  y += 16;
  const bottom = y;
  const draw = [];
  for (const person of people) {
    const start = person.start ?? top + (tall - person.height);
    const end = typeof person.gone === 'number' ? person.gone : bottom;
    draw.push(tag('path', { d: path`M${person.x},${start + person.height}V${end}`, stroke: colors.soft, 'stroke-width': 1 }));
    for (const bar of person.bars) back.push(tag('rect', { x: person.x - 5 + bar.deep * 4, y: bar.from, width: 10, height: Math.max(6, (bar.to ?? bottom) - bar.from), fill: colors.second, stroke: colors.stroke }));
    const faces = [start];
    if (typeof person.gone === 'number') over.push(tag('path', { d: path`M${person.x - 9},${person.gone - 9}l18,18m0,-18l-18,18`, stroke: colors.line, 'stroke-width': 2 }));
    else if (mirror) faces.push(bottom);
    for (const at of faces) {
      over.push(face(person, person.x, at, { words, colors }));
      bounds.add(person.x - person.width / 2, at, person.width, person.height);
    }
  }
  bounds.add(-before, 0).add(people.at(-1).x + after, bottom);
  const areas = boxes.map(box => {
    const own = people.filter(person => person.box === box);
    if (!own.length) return '';
    const left = own[0].x - own[0].width / 2 - 10, right = own.at(-1).x + own.at(-1).width / 2 + 10;
    bounds.add(left, 0, right - left, bottom + (mirror ? tall : 0) + 8);
    return tag('rect', { x: left, y: 0, width: right - left, height: bottom + (mirror ? tall : 0) + 8, fill: box.color ?? 'none', 'fill-opacity': box.color ? 0.35 : null, stroke: colors.groupStroke })
      + words.draw(words.label(box.name, { room: right - left }), (left + right) / 2, boxed / 2 + 4, colors.text);
  });
  return { inside: [...areas, ...frames.filter(frame => frame?.startsWith('<rect')), ...draw, ...back, ...frames.filter(frame => frame && !frame.startsWith('<rect')), ...over], bounds };
}

/** The box or the figure of a person. */
function face(person, x, y, { words, colors }) {
  const { width, height, label, kind } = person;
  const look = { fill: colors.fill, stroke: colors.stroke, 'stroke-width': 1.3 };
  if (kind === 'participant') return tag('rect', { x: x - width / 2, y, width, height, rx: 3, ...look }) + words.draw(label, x, y + height / 2, colors.onFill);
  const signs = {
    boundary: path`M${x - 18},${y + 10}v22m0,-11h10`, control: path`M${x + 2},${y + 6}l7,-5m-7,5l7,5`, entity: path`M${x - 13},${y + 36}h26`,
    database: path`M${x - 14},${y + 9}v22a14,5 0 0 0 28,0v-22M${x - 14},${y + 9}a14,5 0 0 0 28,0a14,5 0 0 0 -28,0`,
  };
  const round = tag('circle', { cx: x, cy: y + 21, r: kind === 'actor' ? 0 : 14, ...look });
  const figure = kind === 'actor' || !signs[kind] && kind !== 'collections' && kind !== 'queue'
    ? tag('circle', { cx: x, cy: y + 9, r: 7, ...look }) + tag('path', { d: path`M${x},${y + 16}v13M${x - 13},${y + 21}h26M${x},${y + 29}l-10,12M${x},${y + 29}l10,12`, fill: 'none', stroke: colors.stroke, 'stroke-width': 1.6 })
    : kind === 'queue' ? tag('path', { d: path`M${x - 16},${y + 8}h30a5,12 0 0 1 0,24h-30a5,12 0 0 1 0,-24a5,12 0 0 1 0,24`, ...look })
      : kind === 'collections' ? tag('rect', { x: x - 12, y: y + 5, width: 28, height: 24, ...look }) + tag('rect', { x: x - 17, y: y + 10, width: 28, height: 24, ...look })
        : (kind === 'database' ? '' : round) + tag('path', { d: signs[kind], ...look, fill: kind === 'database' ? colors.fill : 'none' });
  return figure + words.draw(label, x, y + 44 + label.height / 2, colors.text);
}
