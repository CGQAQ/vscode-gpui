// Classes, entities and requirements: boxes with rows, and lines between them.
import { on, styles } from './colors.mjs';
import { picture } from './graph.mjs';
import { Mistake } from './source.mjs';
import { path, tag } from './svg.mjs';

/** A box with parts below each other. Each part has rows of one or more columns. */
function table(words, parts, { fill, stroke, thick = 1.2, dash, bands }) {
  const columns = Math.max(1, ...parts.flatMap(part => part.rows.map(row => row.length)));
  const widths = new Array(columns).fill(0);
  for (const { rows, middle } of parts) if (!middle) for (const row of rows) row.forEach((label, ix) => widths[ix] = Math.max(widths[ix], label.width));
  const inside = widths.reduce((sum, width) => sum + (width ? width + 20 : 0), 0);
  const width = Math.max(80, inside, ...parts.filter(part => part.middle).flatMap(part => part.rows.map(([label]) => label.width + 28)));
  // The last column has the room that is left.
  const heights = parts.map(({ rows, least = 0 }) => Math.max(least, rows.reduce((sum, row) => sum + Math.max(...row.map(label => label.height)) + 3, 0) + 10));
  const height = heights.reduce((sum, value) => sum + value, 0);
  return {
    width, height, outline: [[-width / 2, -height / 2], [width / 2, -height / 2], [width / 2, height / 2], [-width / 2, height / 2]],
    draw(x, y) {
      const [left, top] = [x - width / 2, y - height / 2];
      const drawn = [];
      let at = top;
      parts.forEach(({ rows, middle, color }, ix) => {
        if (ix) drawn.push(tag('path', { d: path`M${left},${at}H${left + width}`, stroke, 'stroke-width': 1 }));
        let line = at + (heights[ix] - rows.reduce((sum, row) => sum + Math.max(...row.map(label => label.height)) + 3, 0)) / 2;
        rows.forEach((row, number) => {
          const high = Math.max(...row.map(label => label.height)) + 3;
          if (bands && !middle && number % 2) drawn.push(tag('rect', { x: left + 0.6, y: line, width: width - 1.2, height: high, fill: bands }));
          if (middle) drawn.push(words.draw(row[0], x, line + high / 2, color));
          else {
            let from = left + 10;
            row.forEach((label, column) => {
              drawn.push(words.draw(label, from, line + high / 2, color, 'start', label.under ? { 'text-decoration': 'underline' } : {}));
              if (widths[column]) from += widths[column] + 20;
            });
          }
          line += high;
        });
        at += heights[ix];
      });
      return tag('g', {}, tag('rect', { x: left, y: top, width, height, rx: 3, fill, stroke, 'stroke-width': thick, 'stroke-dasharray': dash }), drawn);
    },
  };
}

/** `styles` and `classDef`, which work the same way everywhere. */
class Looks {
  constructor() {
    this.classes = new Map();
    this.own = new Map();
  }

  of(id) {
    if (!this.own.has(id)) this.own.set(id, { classes: [], own: {} });
    return this.own.get(id);
  }

  /** Whether the line was one about the look of something. */
  read(line) {
    let found;
    if ((found = /^classDef\s+(\S+)\s+(.*)$/.exec(line))) for (const name of found[1].split(',')) this.classes.set(name, styles(found[2]));
    else if ((found = /^style\s+(\S+)\s+(.*)$/.exec(line))) for (const id of found[1].split(',')) Object.assign(this.of(id).own, styles(found[2]));
    else if ((found = /^cssClass\s+"([^"]*)"\s+(\S+)$/.exec(line)) || (found = /^class\s+([^\s{]+(?:\s*,\s*[^\s{]+)*)\s+([\w-]+)$/.exec(line))) {
      for (const id of found[1].split(',')) this.of(id.trim()).classes.push(found[2]);
    } else return /^(click|link|callback|linkStyle|href)\s/.test(line);
    return true;
  }

  get(id, colors) {
    const { classes = [], own = {} } = this.own.get(id) ?? {};
    const all = Object.assign({}, this.classes.get('default'), ...classes.map(name => this.classes.get(name)), own);
    const thick = parseFloat(all['stroke-width']);
    return { fill: all.fill ?? colors.fill, stroke: all.stroke ?? colors.stroke, color: all.color ?? (all.fill ? on(all.fill, colors.onFill) : colors.onFill), thick: Number.isFinite(thick) ? thick : undefined, dash: all['stroke-dasharray'] };
  }
}
export { Looks };

const generic = text => {
  let inside = text;
  for (let last = ''; last !== inside;) [last, inside] = [inside, inside.replace(/~([^~]*)~(?!\w)/, '<$1>')];
  return inside;
};
const DIRECTION = /^direction\s+(TB|TD|BT|RL|LR)$/;
const direction = value => value === 'TD' ? 'TB' : value;

const CLASS = '(?:`[^`]+`|[\\p{L}\\p{N}_.-]+?)(?:~[^\\s"]+~)?';
const RELATION = new RegExp(`^(${CLASS})\\s*(?:"([^"]*)")?\\s*(<\\||\\*|o|<|\\(\\))?(--|\\.\\.)(\\|>|\\*|o|>|\\(\\))?\\s*(?:"([^"]*)")?\\s*(${CLASS})\\s*(?::\\s*(.*))?$`, 'u');
const ENDS = { '<|': 'triangle', '|>': 'triangle', '*': 'diamond', o: 'diamond-empty', '<': 'open', '>': 'open', '()': 'ball' };

export function classes(source, { words, colors, settings }) {
  const all = new Map(), lines = [], groups = [], notes = [], looks = new Looks();
  let way = 'TB', open = null, space = null;
  const known = name => {
    const [, id, own] = /^`?([^`~]+)`?(~.*~)?$/.exec(name.trim()) ?? [null, name.trim()];
    if (!all.has(id)) all.set(id, { id, name: id + (own ? generic(own) : ''), kinds: [], fields: [], methods: [], group: space?.id });
    const found = all.get(id);
    if (own) found.name = id + generic(own);
    return found;
  };
  const member = (own, text) => {
    const line = text.trim();
    const kind = /^<<(.+)>>$/.exec(line);
    if (kind) own.kinds.push(kind[1].trim());
    else if (line) (line.includes(')') ? own.methods : own.fields).push(line);
  };
  for (const { text, number } of source.lines.slice(1)) {
    let line = text.trim(), found;
    if (open) {
      if (/^\}/.test(line)) open = null;
      else {
        const ends = /\}\s*$/.test(line) && !/\{[^}]*\}\s*$/.test(line);
        member(open, ends ? line.replace(/\}\s*$/, '') : line);
        if (ends) open = null;
      }
      continue;
    }
    if ((found = DIRECTION.exec(line))) way = direction(found[1]);
    else if ((found = /^namespace\s+([^\s{]+)(?:\s*\["([^"]*)"\])?\s*\{$/.exec(line))) {
      space = { id: `namespace ${found[1]}`, label: found[2] ?? found[1], group: space?.id, outer: space };
      groups.push(space);
    } else if (line === '}' && space) space = space.outer;
    else if ((found = /^note\s+(?:for\s+(\S+)\s+)?"([^"]*)"$/.exec(line))) notes.push({ of: found[1], text: found[2] });
    else if ((found = new RegExp(`^class\\s+(${CLASS})(?:\\s*\\["([^"]*)"\\])?(?:\\s*:::\\s*([\\w-]+))?(?:\\s*<<([^>]+)>>)?\\s*(\\{\\s*(.*))?$`, 'u').exec(line))) {
      const own = known(found[1]);
      if (space) own.group = space.id;
      if (found[2] !== undefined) own.name = found[2];
      if (found[3]) looks.of(own.id).classes.push(found[3]);
      if (found[4]) own.kinds.push(found[4].trim());
      if (found[5]) {
        const rest = found[6].trim();
        if (rest.endsWith('}')) for (const part of rest.slice(0, -1).split(';')) member(own, part);
        else {
          open = own;
          member(own, rest);
        }
      }
    } else if ((found = /^<<(.+?)>>\s+(\S+)$/.exec(line))) known(found[2]).kinds.push(found[1].trim());
    else if ((found = RELATION.exec(line))) {
      const [, from, near, start, kind, end, far, to, label] = found;
      lines.push({ from: known(from).id, to: known(to).id, near, far, start: ENDS[start], end: ENDS[end], dash: kind === '..' ? '4 3' : null, label });
    } else if (looks.read(line)) continue;
    else if ((found = new RegExp(`^(${CLASS})\\s*:(?!:)\\s*(.+)$`, 'u').exec(line))) member(known(found[1]), found[2]);
    else if ((found = new RegExp(`^(${CLASS}):::([\\w-]+)$`, 'u').exec(line))) looks.of(known(found[1]).id).classes.push(found[2]);
    else throw new Mistake(`This doesn't belong into a class diagram: "${line.slice(0, 50)}"`, number);
  }
  if (open) throw new Mistake(`The class "${open.name}" has no "}" at its end.`);
  const row = text => {
    // Abstract and static ones have a sign at the end.
    const sign = /[*$](?=\s*$|\s+\S+$)/.exec(text.replace(/^[^)]*(?=\)|$)/, ''))?.[0] ?? /[$*]\s*$/.exec(text)?.[0].trim();
    const [, call, type] = /^(.*\))\s*[*$]?\s*:?\s*(.*?)\s*[*$]?\s*$/.exec(text) ?? [];
    const label = words.label(generic((call ? `${call}${type ? ` : ${type}` : ''}` : text.replace(/[$*]\s*$/, '')).trim()).replace(/</g, '&lt;'), { room: 600, italic: sign === '*' });
    label.under = sign === '$';
    return [label];
  };
  const empty = settings.class?.hideEmptyMembersBox;
  const parts = [...all.values()].map(own => {
    const look = looks.get(own.id, colors);
    const names = [...own.kinds.map(kind => [words.label(`«${kind}»`, { italic: true, size: words.size * 0.92 })]), [words.label(own.name.replace(/</g, '&lt;'), { bold: true, room: 400 })]];
    const lists = [own.fields, own.methods].map(list => ({ rows: list.map(row), color: look.color, least: 14 }));
    return { id: own.id, group: own.group, node: table(words, [{ rows: names, middle: true, color: look.color }, ...(empty && !own.fields.length && !own.methods.length ? [] : lists)], look) };
  });
  notes.forEach(({ of, text }, ix) => {
    const id = `note ${ix}`;
    parts.push({ id, node: table(words, [{ rows: [[words.label(text)]], middle: true, color: colors.onNote }], { fill: colors.note, stroke: colors.noteStroke }) });
    if (of && all.has(of)) lines.push({ from: of, to: id, dash: '3 3' });
  });
  return picture(words, colors, {
    parts, direction: way, back: colors.back,
    groups: groups.map(({ id, label, group }) => ({ id, group, label: words.label(label, { room: 400 }), fill: colors.groupFill, stroke: colors.groupStroke, color: colors.title })),
    lines: lines.map(line => ({ ...line, color: colors.line, label: line.label ? words.label(line.label) : null, near: line.near && words.label(line.near), far: line.far && words.label(line.far) })),
  });
}

const COUNTS = { '|o': 'zero-one', 'o|': 'zero-one', '||': 'one', '}o': 'many', 'o{': 'many', '}|': 'one-many', '|{': 'one-many' };
const SPOKEN = [[/^(one or zero|zero or one)$/, 'zero-one'], [/^(one or more|one or many|many\(1\)|1\+)$/, 'one-many'], [/^(zero or more|zero or many|many\(0\)|0\+|many)$/, 'many'], [/^(only one|1|one)$/, 'one']];
const spoken = text => SPOKEN.find(([words]) => words.test(text.trim()))?.[1];

export function entities(source, { words, colors }) {
  const all = new Map(), lines = [], looks = new Looks();
  let way = 'TB', open = null;
  const known = (id, alias) => {
    const name = id.replace(/^"([^"]*)"$/, '$1');
    if (!all.has(name)) all.set(name, { id: name, name, rows: [] });
    if (alias) all.get(name).name = alias.replace(/^"([^"]*)"$/, '$1');
    return all.get(name);
  };
  const NAME = '("[^"]+"|[\\p{L}\\p{N}_.*-]+?)(?:\\[([^\\]]+)\\])?';
  const signs = new RegExp(`^${NAME}\\s*(\\|o|\\|\\||\\}o|\\}\\|)\\s*(--|\\.\\.|-\\.|\\.-)\\s*(o\\||\\|\\||o\\{|\\|\\{)\\s*${NAME}\\s*:\\s*(.*)$`, 'u');
  const talk = new RegExp(`^${NAME}\\s+(only one|one or zero|zero or one|one or more|one or many|zero or more|zero or many|many\\([01]\\)|[01]\\+|one|many|1)\\s+(to|optionally to)\\s+(only one|one or zero|zero or one|one or more|one or many|zero or more|zero or many|many\\([01]\\)|[01]\\+|one|many|1)\\s+${NAME}\\s*:\\s*(.*)$`, 'u');
  const attribute = (own, line, number) => {
    const [, type, name, keys, comment] = /^([\p{L}_*][\p{L}\p{N}_()[\],.~<>*-]*)\s+([\p{L}\p{N}_()[\].*-]+)(?:\s+((?:PK|FK|UK)(?:\s*,\s*(?:PK|FK|UK))*))?(?:\s+"([^"]*)")?$/u.exec(line) ?? [];
    if (!type) throw new Mistake(`An attribute has a type and a name, not: "${line.slice(0, 50)}"`, number);
    own.rows.push([type, name, keys ?? '', comment ?? '']);
  };
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if (open) {
      if (line === '}') open = null;
      else {
        attribute(open, line.replace(/\}$/, '').trim(), number);
        if (line.endsWith('}')) open = null;
      }
    } else if ((found = DIRECTION.exec(line))) way = direction(found[1]);
    else if ((found = signs.exec(line))) {
      const [, from, alias, start, kind, end, to, other, label] = found;
      lines.push({ from: known(from, alias).id, to: known(to, other).id, start: COUNTS[start], end: COUNTS[end], dash: kind === '--' ? null : '5 4', label: label.replace(/^"([^"]*)"$/, '$1') });
    } else if ((found = talk.exec(line))) {
      const [, from, alias, start, kind, end, to, other, label] = found;
      lines.push({ from: known(from, alias).id, to: known(to, other).id, start: spoken(start), end: spoken(end), dash: kind === 'to' ? null : '5 4', label: label.replace(/^"([^"]*)"$/, '$1') });
    } else if (looks.read(line)) continue;
    else if ((found = new RegExp(`^${NAME}(?:\\s*:::\\s*([\\w,-]+))?\\s*(\\{\\s*(.*))?$`, 'u').exec(line))) {
      const own = known(found[1], found[2]);
      if (found[3]) looks.of(own.id).classes.push(...found[3].split(','));
      if (found[4]) {
        const rest = found[5].trim();
        if (rest && rest !== '}') attribute(own, rest.replace(/\}$/, '').trim(), number);
        if (!rest.endsWith('}')) open = own;
      }
    } else throw new Mistake(`This doesn't belong into a diagram of entities: "${line.slice(0, 50)}"`, number);
  }
  if (open) throw new Mistake(`The entity "${open.name}" has no "}" at its end.`);
  const parts = [...all.values()].map(({ id, name, rows }) => {
    const look = looks.get(id, colors);
    // Columns without a text take no room.
    const used = [0, 1, 2, 3].filter(ix => rows.some(row => row[ix]));
    return { id, node: table(words, [{ rows: [[words.label(name, { bold: true, room: 300 })]], middle: true, color: look.color, least: rows.length ? 34 : 60 },
      ...(rows.length ? [{ rows: rows.map(row => used.map(ix => words.label(row[ix], { room: 260 }))), color: look.color }] : [])], { ...look, bands: colors.second }) };
  });
  return picture(words, colors, { parts, direction: way, between: 70, beside: 70, lines: lines.map(line => ({ ...line, color: colors.line, label: line.label ? words.label(line.label) : null })) });
}

const FIELDS = { id: 'Id', text: 'Text', risk: 'Risk', verifymethod: 'Verification', type: 'Type', docref: 'Doc Ref' };
const KIND = { requirement: 'Requirement', functionalrequirement: 'Functional Requirement', interfacerequirement: 'Interface Requirement', performancerequirement: 'Performance Requirement', physicalrequirement: 'Physical Requirement', designconstraint: 'Design Constraint', element: 'Element' };

export function requirements(source, { words, colors }) {
  const all = new Map(), lines = [], looks = new Looks();
  let way = 'TB', open = null;
  const bare = text => text.trim().replace(/^"([^"]*)"$/, '$1');
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if (open) {
      if (line === '}') open = null;
      else if ((found = /^(\w+)\s*:\s*(.*)$/.exec(line)) && FIELDS[found[1].toLowerCase()]) open.rows.push([FIELDS[found[1].toLowerCase()], bare(found[2])]);
      else throw new Mistake(`This doesn't belong into "${open.id}": "${line.slice(0, 50)}"`, number);
    } else if ((found = DIRECTION.exec(line))) way = direction(found[1]);
    else if ((found = /^(\w+)\s+("[^"]+"|[^\s{:]+)(?:\s*:::\s*([\w,-]+))?\s*\{$/.exec(line)) && KIND[found[1].toLowerCase()]) {
      open = { id: bare(found[2]), kind: KIND[found[1].toLowerCase()], rows: [] };
      all.set(open.id, open);
      if (found[3]) looks.of(open.id).classes.push(...found[3].split(','));
    } else if ((found = /^("[^"]+"|\S+)\s+-\s+(\w+)\s+->\s+("[^"]+"|\S+)$/.exec(line))) lines.push({ from: bare(found[1]), to: bare(found[3]), label: found[2], number });
    else if ((found = /^("[^"]+"|\S+)\s+<-\s+(\w+)\s+-\s+("[^"]+"|\S+)$/.exec(line))) lines.push({ from: bare(found[3]), to: bare(found[1]), label: found[2], number });
    else if (!looks.read(line)) throw new Mistake(`This doesn't belong into a diagram of requirements: "${line.slice(0, 50)}"`, number);
  }
  for (const { from, to, number } of lines) for (const id of [from, to]) if (!all.has(id)) throw new Mistake(`There is no requirement or element "${id}".`, number);
  const parts = [...all.values()].map(({ id, kind, rows }) => {
    const look = looks.get(id, colors);
    return { id, node: table(words, [
      { rows: [[words.label(`«${kind}»`, { size: words.size * 0.92 })], [words.label(id, { bold: true, room: 300 })]], middle: true, color: look.color },
      ...(rows.length ? [{ rows: rows.map(([name, value]) => [words.label(`${name}: ${value}`, { room: 300 })]), color: look.color }] : []),
    ], look) };
  });
  return picture(words, colors, { parts, direction: way, lines: lines.map(({ from, to, label }) => ({ from, to, label: words.label(`«${label}»`), color: colors.line, end: 'open', start: label === 'contains' ? undefined : undefined, dash: label === 'contains' ? null : '5 4' })) });
}
