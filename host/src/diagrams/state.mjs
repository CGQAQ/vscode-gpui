// State diagrams: `[*] --> Still`.
import { picture } from './graph.mjs';
import { node } from './shapes.mjs';
import { Mistake } from './source.mjs';
import { path, tag } from './svg.mjs';
import { Looks } from './tables.mjs';

const NAME = '(\\[\\*\\]|\\[H\\*?\\]|"[^"]+"|[^\\s:{}<>"]+?)';
const KINDS = { fork: 'fork', join: 'fork', choice: 'diamond', start: 'start', end: 'end', history: 'history', 'history*': 'history' };

export function states(source, { words, colors }) {
  const all = new Map(), lines = [], groups = [], looks = new Looks(), open = [];
  let way = 'TB', note = null, count = 0;
  const scope = () => open.at(-1)?.part ?? open.at(-1)?.id;
  const known = id => {
    if (!all.has(id)) all.set(id, { id, name: id, more: [], kind: 'state', group: scope() });
    return all.get(id);
  };
  const place = (text, side) => {
    const [, id, look] = /^(.*?)(?::::([\w-]+))?$/.exec(text.trim());
    if (/^\[H\*?\]$/.test(id)) return Object.assign(known(`${id} ${scope()}`), { name: id.slice(1, -1), kind: 'history' }).id;
    const own = id === '[*]' ? known(`[*] ${side} ${scope()}`) : known(id.replace(/^"(.*)"$/, '$1'));
    if (id === '[*]') own.kind = side;
    if (look) looks.of(own.id).classes.push(look);
    return own.id;
  };
  const enter = (id, name) => {
    const own = known(id);
    own.kind = 'group';
    if (name) own.name = name;
    let group = groups.find(group => group.id === id);
    if (!group) groups.push(group = { id, group: own.group });
    open.push(group);
  };
  for (const { text, number } of source.lines.slice(1)) {
    for (const piece of note ? [text] : text.split(/;\s*(?=$|\S)/)) {
      const line = piece.trim();
      let found;
      if (!line) continue;
      if (note) {
        if (/^end\s*note$/i.test(line)) note = null;
        else note.text += (note.text ? '\n' : '') + line;
      } else if ((found = /^direction\s+(TB|TD|BT|RL|LR)$/.exec(line))) {
        const value = found[1] === 'TD' ? 'TB' : found[1];
        if (open.length) open.at(-1).direction = value; else way = value;
      } else if ((found = /^note\s+(left|right)\s+of\s+([^\s:]+)\s*(?::\s*(.*))?$/i.exec(line))) {
        const own = { id: `note ${++count}`, kind: 'note', of: known(found[2]).id, side: found[1].toLowerCase(), text: found[3] ?? '' };
        own.group = known(found[2]).group;
        all.set(own.id, own);
        if (found[3] === undefined) note = own;
      } else if ((found = /^note\s+"([^"]*)"\s+as\s+(\S+)$/i.exec(line))) all.set(found[2], { id: found[2], kind: 'note', text: found[1], group: scope() });
      else if (/^(--)$/.test(line)) {
        const group = open.at(-1);
        if (!group) throw new Mistake('Only a state with others in it can have parts beside each other.', number);
        // What came before is the first part.
        if (!group.part) {
          group.part = `${group.id} part 1`;
          groups.push({ id: group.part, group: group.id, bare: true });
          for (const own of [...all.values(), ...groups]) if (own.group === group.id && own.id !== group.part) own.group = group.part;
          group.parts = 1;
        }
        group.part = `${group.id} part ${++group.parts}`;
        groups.push({ id: group.part, group: group.id, bare: true });
      } else if (line === '}') {
        if (!open.pop()) throw new Mistake('There is nothing that "}" could close.', number);
      } else if ((found = /^state\s+"([^"]*)"\s+as\s+([^\s{:]+)\s*(\{)?$/i.exec(line))) {
        if (found[3]) enter(found[2], found[1]); else known(found[2]).name = found[1];
      } else if ((found = /^state\s+(\S+)\s+(?:<<([\w*]+)>>|\[\[([\w*]+)\]\])$/i.exec(line))) {
        known(found[1]).kind = KINDS[(found[2] ?? found[3]).toLowerCase()] ?? 'state';
      } else if ((found = /^state\s+(?:"([^"]+)"|([^\s{]+))\s*\{(?:\s*(\}))?$/i.exec(line))) {
        enter(found[1] ?? found[2]);
        if (found[3]) open.pop();
      } else if ((found = /^state\s+(\S+?)(?:\s*:\s*(.*))?$/i.exec(line))) {
        const own = known(found[1]);
        if (found[2]) own.name = found[2];
      } else if (looks.read(line)) continue;
      else if ((found = new RegExp(`^${NAME}(:::[\\w-]+)?\\s*-->\\s*${NAME}(:::[\\w-]+)?\\s*(?::\\s*(.*))?$`).exec(line))) {
        lines.push({ from: place(found[1] + (found[2] ?? ''), 'start'), to: place(found[3] + (found[4] ?? ''), 'end'), label: found[5] });
      } else if ((found = /^([^\s:]+)\s*:(?!:)\s*(.+)$/.exec(line))) {
        const own = known(found[1]);
        if (own.told) own.more.push(found[2]); else [own.told, own.name] = [true, found[2]];
      } else if (/^hide empty description$/i.test(line) || /^scale\s/.test(line)) continue;
      else if (/^\S+$/.test(line)) place(line, 'start');
      else throw new Mistake(`This doesn't belong into a state diagram: "${line.slice(0, 50)}"`, number);
    }
  }
  if (open.length) throw new Mistake(`The state "${open.at(-1).id}" has no "}" at its end.`);
  const inside = new Set(groups.map(group => group.id));
  const parts = [...all.values()].filter(own => !inside.has(own.id)).map(own => {
    const look = looks.get(own.id, colors);
    if (own.kind === 'note') {
      if (own.of) lines.push(own.side === 'left' ? { from: own.id, to: own.of, note: true } : { from: own.of, to: own.id, note: true });
      return { id: own.id, group: own.group, node: node('rect', words.label(own.text), words, { fill: colors.note, stroke: colors.noteStroke, color: colors.onNote }) };
    }
    const label = words.label(own.kind === 'state' || own.kind === 'history' ? own.name : '');
    const inner = colors.line;
    if (own.more.length) return { id: own.id, group: own.group, node: described(words, own, look) };
    const shape = own.kind === 'history' ? 'circle' : own.kind === 'state' ? 'rounded' : own.kind === 'fork' && /[LR]/.test(way[0]) ? 'fork-high' : own.kind;
    return { id: own.id, group: own.group, node: own.kind === 'diamond' ? small(look) : node(shape, label, words, { ...look, inner }) };
  });
  return picture(words, colors, {
    parts, direction: way,
    groups: groups.map(({ id, group, direction, bare }) => {
      const look = looks.get(id, { ...colors, fill: colors.groupFill, stroke: colors.groupStroke === 'none' ? colors.stroke : colors.groupStroke, onFill: colors.title });
      return { id, group, direction, label: words.label(bare ? '' : all.get(id).name), fill: bare ? 'none' : look.fill, stroke: look.stroke, color: look.color, dash: bare ? '4 3' : look.dash, rule: !bare, round: bare ? 0 : 6 };
    }),
    lines: lines.map(line => line.note ? { ...line, color: colors.noteStroke, dash: '4 3' } : { ...line, color: colors.line, end: 'arrow', label: line.label ? words.label(line.label) : null }),
  });
}

/** A choice has no text. */
function small({ fill, stroke, thick = 1.2 }) {
  const outline = [[0, -16], [16, 0], [0, 16], [-16, 0]];
  return { width: 32, height: 32, outline, draw: (x, y) => tag('path', { d: path`M${x},${y - 16}l16,16l-16,16l-16,-16Z`, fill, stroke, 'stroke-width': thick }) };
}

/** A state with a name and more lines about it. */
function described(words, { name, more }, { fill, stroke, color, thick = 1.2, dash }) {
  const [title, text] = [words.label(name), words.label(more.join('\n'))];
  const [width, height] = [Math.max(title.width, text.width) + 28, title.height + text.height + 22];
  return {
    width, height, outline: [[-width / 2, -height / 2], [width / 2, -height / 2], [width / 2, height / 2], [-width / 2, height / 2]],
    draw(x, y) {
      const top = y - height / 2, line = top + title.height + 10;
      return tag('g', {}, tag('rect', { x: x - width / 2, y: top, width, height, rx: 6, fill, stroke, 'stroke-width': thick, 'stroke-dasharray': dash }),
        tag('path', { d: path`M${x - width / 2},${line}H${x + width / 2}`, stroke, 'stroke-width': 1 }), words.draw(title, x, top + 5 + title.height / 2, color), words.draw(text, x, line + 6 + text.height / 2, color));
    },
  };
}
