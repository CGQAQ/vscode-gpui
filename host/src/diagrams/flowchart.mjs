// Flowcharts: `flowchart LR; A[Start] --> B{Question}`.
import { styles, on } from './colors.mjs';
import { picture } from './graph.mjs';
import { known, node } from './shapes.mjs';
import { loose, Mistake } from './source.mjs';

/** As in Mermaid. More of them take very long to draw. */
const MOST = 500;
const NAME = /(?:[\p{L}\p{N}!#$%'*+.`?\\_/]|-(?=[^>\-.\s])|=(?!=)|&(?=[^\s&]))+/uy;
/** The brackets around a text and the shape that they stand for, long ones first. */
const BRACKETS = [
  ['(((', ')))', 'doublecircle'], ['((', '))', 'circle'], ['([', '])', 'stadium'], ['(-', '-)', 'ellipse'], ['(', ')', 'rounded'],
  ['[[', ']]', 'subroutine'], ['[(', ')]', 'cylinder'], ['[/', '/]', 'lean-r'], ['[/', '\\]', 'trap-b'], ['[\\', '\\]', 'lean-l'], ['[\\', '/]', 'trap-t'], ['[', ']', 'rect'],
  ['{{', '}}', 'hexagon'], ['{', '}', 'diamond'], ['>', ']', 'odd'],
];
const DIRECTIONS = { TB: 'TB', TD: 'TB', BT: 'BT', LR: 'LR', RL: 'RL', '>': 'LR', '<': 'RL', '^': 'BT', v: 'TB' };

class Reader {
  constructor(lines) {
    this.text = lines.map(({ text }) => text).join('\n');
    this.numbers = lines.map(({ number }) => number);
    this.at = 0;
    this.nodes = new Map();
    this.lines = [];
    this.groups = [];
    this.classes = new Map();
    this.lineStyles = [];
    this.open = [];
    this.direction = 'TB';
  }

  fail(message) {
    const row = this.text.slice(0, this.at).split('\n').length - 1;
    throw new Mistake(message, this.numbers[Math.min(row, this.numbers.length - 1)]);
  }

  match(pattern) {
    const own = new RegExp(pattern.source, pattern.flags.replace('y', '') + 'y');
    own.lastIndex = this.at;
    const found = own.exec(this.text);
    if (found) this.at += found[0].length;
    return found;
  }

  read() {
    const [, direction] = this.match(/\s*(?:flowchart-elk|flowchart|graph)\b[ \t]*(TB|TD|BT|RL|LR|[<>^v])?[ \t]*(?=[;\n]|$)/) ?? this.fail('A flowchart begins with its direction, such as "flowchart LR".');
    if (direction) this.direction = DIRECTIONS[direction];
    for (;;) {
      this.match(/[\s;]+/);
      if (this.at >= this.text.length) break;
      this.statement();
    }
    if (this.open.length) this.fail('A "subgraph" has no "end".');
    return this;
  }

  statement() {
    if (this.match(/subgraph(?=[\s;]|$)/)) return this.group();
    if (this.match(/end(?=[\s;]|$)/)) {
      if (!this.open.pop()) this.fail('There is no "subgraph" that "end" could close.');
      return;
    }
    let found;
    if ((found = this.match(/direction[ \t]+(TB|TD|BT|RL|LR)\b/))) {
      if (this.open.length) this.open.at(-1).direction = DIRECTIONS[found[1]];
      return;
    }
    if ((found = this.match(/classDef[ \t]+([^\s;]+)[ \t]+([^\n;]*)/))) {
      for (const name of found[1].split(',')) this.classes.set(name, { ...this.classes.get(name), ...styles(found[2].replace(/\\,/g, ' ')) });
      return;
    }
    if ((found = this.match(/class[ \t]+([^\n;]+?)[ \t]+([\w-]+)[ \t]*(?=[\n;]|$)/))) {
      for (const id of found[1].split(',')) this.look(id.trim()).classes.push(found[2]);
      return;
    }
    if ((found = this.match(/style[ \t]+([^\s;]+)[ \t]+([^\n;]*)/))) {
      for (const id of found[1].split(',')) Object.assign(this.look(id).own, styles(found[2]));
      return;
    }
    if ((found = this.match(/linkStyle[ \t]+(default|[\d, ]+)[ \t]+([^\n;]*)/))) {
      const [, which, text] = found, kind = /^interpolate[ \t]+(\w+)[ \t]*/.exec(text);
      this.lineStyles.push({ which: which === 'default' ? null : which.split(',').map(Number), kind: kind?.[1], look: styles(kind ? text.slice(kind[0].length) : text) });
      return;
    }
    if (this.match(/(?:click|href)[ \t]+[^\n;]*/)) return;
    this.chain();
    if (!this.match(/[ \t]*(?=[\n;]|$)/)) this.fail(`Nothing can follow here: ${this.rest()}`);
  }

  rest() {
    return `"${this.text.slice(this.at).split('\n')[0].trim().slice(0, 40)}"`;
  }

  /** What `style` and `class` say about an id that can come later. */
  look(id) {
    this.looks ??= new Map();
    if (!this.looks.has(id)) this.looks.set(id, { classes: [], own: {} });
    return this.looks.get(id);
  }

  group() {
    const [, line] = this.match(/[ \t]*([^\n;]*)/);
    const [, id, , text] = /^([^\s[\]"]+)\s*(\[\s*"?([\s\S]*?)"?\s*\])\s*$/.exec(line.trim()) ?? [];
    const title = line.trim().replace(/^"([\s\S]*)"$/, '$1');
    const group = { id: id ?? (/\s/.test(title) || !title ? `subgraph ${this.groups.length + 1} ${title}` : title), label: text ?? title, group: this.open.at(-1)?.id };
    // A group can name one again.
    const before = this.groups.find(other => other.id === group.id);
    if (before) return void this.open.push(before);
    this.groups.push(group);
    this.nodes.delete(group.id);
    this.open.push(group);
  }

  /** `A & B --> C & D --> E` */
  chain() {
    let from = this.list();
    for (;;) {
      const back = this.at;
      this.match(/[ \t]*\n?[ \t]*/);
      const line = this.link();
      if (!line) {
        this.at = back;
        return;
      }
      this.match(/\s*/);
      const to = this.list();
      if (this.lines.length + from.length * to.length > MOST) this.fail(`A flowchart can have ${MOST} links, and this one has more.`);
      for (const start of from) for (const end of to) this.lines.push({ ...line, from: start, to: end });
      from = to;
    }
  }

  list() {
    const all = [this.node()];
    while (this.match(/\s*&\s*/)) all.push(this.node());
    return all;
  }

  node() {
    const id = this.match(NAME)?.[0] ?? this.fail(/^\s*$/.test(this.text.slice(this.at).split('\n')[0]) ? 'A node is missing at the end.' : `Here has to be a node: ${this.rest()}`);
    if (/^end$/.test(id)) this.fail('"end" is no name for a node. Write "End" instead.');
    const isGroup = this.groups.some(group => group.id === id);
    let own = this.nodes.get(id);
    if (!own && !isGroup) this.nodes.set(id, own = { id, label: id, shape: 'rect', group: this.open.at(-1)?.id });
    // A node belongs to the group that names it last.
    else if (own && this.open.length && own.group === undefined) own.group = this.open.at(-1).id;
    if (this.text.startsWith('@{', this.at)) this.details(own ?? {});
    else this.shape(own ?? {});
    for (let found; (found = this.match(/:::([\w-]+)/));) this.look(id).classes.push(found[1]);
    return id;
  }

  shape(own) {
    for (const [start, end, shape] of BRACKETS) {
      if (!this.text.startsWith(start, this.at)) continue;
      const back = this.at;
      this.at += start.length;
      const text = this.words(end, BRACKETS.some(other => other[0] === start && other[1] !== end));
      if (text === null) {
        this.at = back;
        continue;
      }
      Object.assign(own, { label: text, shape });
      return;
    }
    if (/[[({]/.test(this.text[this.at] ?? '')) this.fail(`The bracket of ${this.rest()} isn't closed.`);
  }

  /** A text up to `end`. In quotes it can have brackets. */
  words(end, unsure) {
    const quoted = this.match(/\s*"([^"]*)"\s*/);
    if (quoted) {
      if (this.text.startsWith(end, this.at)) {
        this.at += end.length;
        return quoted[1];
      }
      if (unsure) return null;
      this.fail(`After the text there has to be ${end}`);
    }
    const stop = this.text.indexOf(end, this.at);
    const text = stop < 0 ? '' : this.text.slice(this.at, stop);
    if (stop < 0 || /\n\s*\n|[[\](){}"](?![^<]*>)/.test(text)) {
      if (unsure || stop < 0) return null;
      this.fail('A text with brackets or quotes needs quotes around all of it.');
    }
    this.at = stop + end.length;
    return text;
  }

  /** `A@{ shape: doc, label: "Text" }` */
  details(own) {
    this.at++;
    const from = this.at;
    let quoted = false;
    for (; this.at < this.text.length; this.at++) {
      if (this.text[this.at] === '"') quoted = !quoted;
      if (this.text[this.at] === '}' && !quoted) break;
    }
    this.at++;
    const found = loose(this.text.slice(from, this.at));
    if (found.shape !== undefined) own.shape = known(found.shape) ?? this.fail(`There is no shape with the name "${found.shape}".`);
    if (found.label !== undefined) own.label = String(found.label);
    else if (found.icon || found.img) own.label = '';
  }

  link() {
    this.match(/[\w-]+@(?=[xo<]?[-=~])/);
    const back = this.at;
    let found = this.match(/~~~+/);
    if (found) return { hidden: true, length: found[0].length - 2 };
    if ((found = this.match(/([xo<]?)(--+|==+)([-=xo>])/)) || (found = this.match(/([xo<]?)(-?\.+)(-[xo>]?)/))) {
      const [all, start, middle, end] = found;
      const dotted = middle.includes('.');
      // `--` and `==` alone begin a text.
      const line = {
        kind: dotted ? 'dotted' : middle[0] === '=' ? 'thick' : 'plain', start: ENDS[start], end: ENDS[end.at(-1)],
        length: dotted ? middle.replace('-', '').length : middle.length - 1,
      };
      if (/\w/.test(start) && !/\s/.test(this.text[back - 1] ?? ' ')) line.start = undefined;
      if (/[xo]/.test(all.at(-1)) && /[\p{L}\p{N}]/u.test(this.text[this.at] ?? '')) this.at--, line.end = undefined;
      const text = this.match(/[ \t]*\|([^|]*)\|/);
      if (text) line.label = text[1].trim().replace(/^"([\s\S]*)"$/, '$1');
      return line;
    }
    if ((found = this.match(/([xo<]?)(--|==|-\.)\s*(?:"([^"]*)"\s*|((?:(?!--|==|\.-)[^\n|])+?)\s*)(--+[-xo>]|==+[=xo>]|\.+-[xo>]?)/))) {
      const [, start, kind, quoted, plain, end] = found;
      return {
        kind: { '--': 'plain', '==': 'thick', '-.': 'dotted' }[kind], start: ENDS[start], end: ENDS[end.at(-1)], label: (quoted ?? plain).trim(),
        length: end[0] === '.' ? end.replace(/[^.]/g, '').length : end.length - 2,
      };
    }
    this.at = back;
    return null;
  }
}

const ENDS = { '>': 'arrow', '<': 'arrow', x: 'cross', o: 'circle' };

export function flowchart(source, { words, colors, settings }) {
  const read = new Reader(source.lines).read();
  const room = settings.flowchart?.wrappingWidth ?? 200;
  const looks = read.looks ?? new Map();
  const styled = id => {
    const { classes = [], own = {} } = looks.get(id) ?? {};
    return Object.assign({}, read.classes.get('default'), ...classes.map(name => read.classes.get(name)), own);
  };
  const parts = [...read.nodes.values()].filter(({ id }) => !read.groups.some(group => group.id === id)).map(({ id, label, shape, group }) => {
    const own = styled(id), fill = own.fill ?? colors.fill;
    const color = own.color ?? (own.fill ? on(own.fill, colors.onFill) : shape === 'text' || shape.startsWith('brace') ? colors.text : colors.onFill);
    const text = words.label(label, { room, size: number(own['font-size']) ?? words.size, bold: /^(bold|[6-9]00)$/.test(own['font-weight'] ?? ''), italic: own['font-style'] === 'italic' });
    return { id, group, node: node(shape === 'fork' && /[LR]/.test(read.direction[0]) ? 'fork-high' : shape, text, words, { fill, stroke: own.stroke ?? colors.stroke, color, thick: number(own['stroke-width']), dash: own['stroke-dasharray'], opacity: own.opacity, inner: shape === 'hourglass' ? colors.stroke : colors.line }) };
  });
  const groups = read.groups.map(({ id, label, group, direction }) => {
    const own = styled(id);
    return { id, group, direction, label: words.label(label, { room: 400 }), fill: own.fill ?? colors.groupFill, stroke: own.stroke ?? colors.groupStroke, color: own.color ?? (own.fill ? on(own.fill, colors.title) : colors.title), dash: own['stroke-dasharray'], thick: number(own['stroke-width']) };
  });
  const lines = read.lines.map((line, index) => {
    const own = {};
    let kind;
    for (const { which, look, kind: curve } of read.lineStyles) if (!which || which.includes(index)) {
      Object.assign(own, look);
      kind = curve ?? kind;
    }
    return {
      ...line, color: own.stroke ?? colors.line, thick: number(own['stroke-width']) ?? (line.kind === 'thick' ? 3 : 1.4), dash: own['stroke-dasharray'] ?? (line.kind === 'dotted' ? '3 3' : null), kind,
      label: line.label ? words.label(line.label, { room }) : null, labelColor: own.color, opacity: own.opacity,
    };
  });
  const { curve = 'basis', nodeSpacing: beside, rankSpacing: between } = settings.flowchart ?? {};
  return picture(words, colors, { parts, lines, groups, direction: read.direction, kind: String(curve), beside: size(beside), between: size(between) });
}

const number = text => { const value = parseFloat(text); return Number.isFinite(value) ? value : undefined; };
const size = value => typeof value === 'number' && value >= 0 && value < 1000 ? value : undefined;
