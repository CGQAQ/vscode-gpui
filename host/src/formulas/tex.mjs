// Reads formulas in the language of TeX. The result is a tree that says what
// stands where, for the page of the preview and for the cells of notebooks.
import { ACCENTS, ARROWS, BELOW, fence, functionOf, letter, PLAIN, SPACES, SYMBOLS } from './symbols.mjs';

const LONGEST = 64 * 1024, DEEPEST = 120, MOST = 1000;

export class TexError extends Error {}

const FONTS = { mathrm: 'rm', mathnormal: 'it', mathit: 'it', mathbf: 'bf', bold: 'bf', boldsymbol: 'bi', bm: 'bi', pmb: 'bi', mathsf: 'sf', mathtt: 'tt', mathbb: 'bb', Bbb: 'bb',
  mathcal: 'cal', mathscr: 'cal', mathfrak: 'frak', frak: 'frak', mathup: 'rm' };
/** These count until their group ends. */
const REST_FONTS = { rm: 'rm', it: 'it', bf: 'bf', sf: 'sf', tt: 'tt', cal: 'cal' };
const TEXTS = { text: '', textrm: '', textnormal: '', textup: '', mbox: '', hbox: '', textbf: 'bf', textmd: '', textit: 'it', emph: 'it', textsl: 'it', textsf: 'sf', texttt: 'tt' };
const STYLES = { displaystyle: 0, textstyle: 1, scriptstyle: 2, scriptscriptstyle: 3 };
const SIZES = { tiny: 0.5, sixptsize: 0.6, scriptsize: 0.7, footnotesize: 0.8, small: 0.9, normalsize: 1, large: 1.2, Large: 1.44, LARGE: 1.728, huge: 2.074, Huge: 2.488 };
const CLASSES = { mathord: 'ord', mathop: 'op', mathbin: 'bin', mathrel: 'rel', mathopen: 'open', mathclose: 'close', mathpunct: 'punct', mathinner: 'inner' };
const BIG = { big: 1.2, Big: 1.8, bigg: 2.4, Bigg: 3 };
const FRACTIONS = { frac: {}, dfrac: { style: 0 }, tfrac: { style: 1 }, cfrac: { style: 0 }, binom: { bar: 0, left: '(', right: ')' },
  dbinom: { bar: 0, left: '(', right: ')', style: 0 }, tbinom: { bar: 0, left: '(', right: ')', style: 1 } };
const BETWEEN = { over: {}, atop: { bar: 0 }, choose: { bar: 0, left: '(', right: ')' }, brace: { bar: 0, left: '{', right: '}' }, brack: { bar: 0, left: '[', right: ']' } };
const TEXT_ACCENTS = { "'": '\u0301', '`': '\u0300', '^': '\u0302', '"': '\u0308', '~': '\u0303', '=': '\u0304', '.': '\u0307', u: '\u0306', v: '\u030C', H: '\u030B', r: '\u030A', c: '\u0327' };
const ABBREVIATIONS = {
  '\\pmod': ['{\\ (\\operatorname{mod}\\ #1)}', 1], '\\pod': ['{\\ (#1)}', 1], '\\mod': ['{\\quad\\operatorname{mod}\\ #1}', 1], '\\bmod': ['\\mathbin{\\operatorname{mod}}', 0],
  '\\stackrel': ['\\mathrel{\\overset{#1}{#2}}', 2], '\\iff': ['\\;\\Longleftrightarrow\\;', 0], '\\implies': ['\\;\\Longrightarrow\\;', 0], '\\impliedby': ['\\;\\Longleftarrow\\;', 0],
  '\\varlimsup': ['\\operatorname*{\\overline{lim}}', 0], '\\varliminf': ['\\operatorname*{\\underline{lim}}', 0], '\\bra': ['\\langle#1|', 1], '\\ket': ['|#1\\rangle', 1],
  '\\braket': ['\\langle#1\\rangle', 1], '\\set': ['\\{\\,#1\\,\\}', 1], '\\Set': ['\\left\\{\\,#1\\,\\right\\}', 1], '\\Bra': ['\\left\\langle#1\\right|', 1], '\\Ket': ['\\left|#1\\right\\rangle', 1], '\\TeX': ['\\text{TeX}', 0], '\\LaTeX': ['\\text{LaTeX}', 0], '\\KaTeX': ['\\text{KaTeX}', 0],
  '\\substack': ['\\begin{subarray}{c}#1\\end{subarray}', 1], '\\notin': ['\\mathrel{∉}', 0], '\\dotsi': ['\\!\\cdots', 0],
};

const matrix = (left, right, more) => ({ left, right, align: 'c', ...more });
const TABLES = {
  matrix: matrix(), pmatrix: matrix('(', ')'), bmatrix: matrix('[', ']'), Bmatrix: matrix('{', '}'), vmatrix: matrix('|', '|'), Vmatrix: matrix('‖', '‖'),
  smallmatrix: matrix('', '', { kind: 'small', style: 2 }), cases: { left: '{', right: '', align: 'l', kind: 'cases' }, dcases: { left: '{', right: '', align: 'l', kind: 'cases', style: 0 },
  rcases: { left: '', right: '}', align: 'l', kind: 'cases' }, drcases: { left: '', right: '}', align: 'l', kind: 'cases', style: 0 },
  array: { columns: true }, darray: { columns: true, style: 0 }, subarray: { columns: true, kind: 'small', style: 2 },
  aligned: { kind: 'aligned' }, split: { kind: 'aligned' }, align: { kind: 'aligned', numbered: true }, alignedat: { kind: 'aligned', counted: true }, alignat: { kind: 'aligned', counted: true, numbered: true },
  eqnarray: { kind: 'aligned', align: 'rcl', numbered: true }, gathered: { kind: 'gathered', align: 'c' }, gather: { kind: 'gathered', align: 'c', numbered: true },
  multline: { kind: 'gathered', align: 'c', numbered: 'once' }, equation: { kind: 'gathered', align: 'c', numbered: true },
};

const sign = (text, kind, more) => ({ k: 'sign', text, kind, ...more });
const row = items => items.length === 1 ? items[0] : { k: 'row', items };

/** Splits a text into signs and names of commands. */
function* split(text) {
  const next = /%[^\n]*(?:\n\s*|$)|\s+|\\([a-zA-Z@]+)\s*|\\[^]|[^]/uy;
  for (let match; (match = next.exec(text));) {
    const [token, name] = match;
    if (token[0] === '%') continue;
    yield name ? '\\' + name : /^\s/.test(token) ? ' ' : token;
  }
}

const tokens = text => [...split(text)];
/** How many arguments the text of a macro takes. */
const taken = text => Math.max(0, ...[...text.matchAll(/#(\d)/g)].map(match => Number(match[1])));

class Reader {
  #left; #names = [new Map()]; #font; #depth = 0; #expanded = 0;

  constructor(text, { macros = {}, globals = new Map(), number }) {
    this.#left = tokens(text).reverse();
    this.number = number;
    for (const [name, [body, count]] of Object.entries(ABBREVIATIONS)) this.#names[0].set(name, { body: tokens(body), count });
    for (const [name, body] of Object.entries(macros)) {
      if (typeof body === 'string') this.#names[0].set(name.startsWith('\\') ? name : '\\' + name, { body: tokens(body), count: taken(body) });
    }
    // What a formula defines outside of any group counts for the next ones, too.
    this.#names.push(globals);
  }

  // The tokens.

  #known(name) {
    for (let i = this.#names.length - 1; i >= 0; i--) if (this.#names[i].has(name)) return this.#names[i].get(name);
  }

  /** The next token, with everything that a macro stands for. */
  #take(keepSpace = false) {
    for (;;) {
      const token = this.#left.pop();
      if (token === ' ' && !keepSpace) continue;
      const macro = token?.length > 1 || token === '~' ? this.#known(token) : undefined;
      if (!macro) return token;
      if (++this.#expanded > MOST) throw new TexError('Too many expansions: infinite loop or need to increase maxExpand setting');
      const values = Array.from({ length: macro.count }, (_, i) => i === 0 && macro.first !== undefined && this.#peek() !== '[' ? macro.first : i === 0 && macro.first !== undefined ? this.#option() : this.#argument(token));
      const body = [];
      for (let i = 0; i < macro.body.length; i++) {
        const part = macro.body[i];
        if (part === '#' && /^\d$/.test(macro.body[i + 1] ?? '')) body.push(...values[Number(macro.body[++i]) - 1] ?? []);
        else body.push(part);
      }
      if (this.#left.length + body.length > LONGEST) throw new TexError('The formula is too long.');
      for (let i = body.length - 1; i >= 0; i--) this.#left.push(body[i]);
    }
  }

  #peek(keepSpace) {
    const token = this.#take(keepSpace);
    if (token !== undefined) this.#left.push(token);
    return token;
  }

  /** Takes the next token if it is this one. */
  #has(token) {
    if (this.#peek() !== token) return false;
    this.#take();
    return true;
  }

  #skipSpace() { while (this.#left.at(-1) === ' ') this.#left.pop(); }

  /** The tokens of an argument, before anybody has looked at them. */
  #argument(command) {
    this.#skipSpace();
    const first = this.#left.pop();
    if (first === undefined || first === '}') throw new TexError(`Expected group as argument to '${command}'`);
    if (first !== '{') return [first];
    const found = [];
    for (let depth = 1; ;) {
      const token = this.#left.pop();
      if (token === undefined) throw new TexError("Unexpected end of input in a macro argument, expected '}'");
      if (token === '{') depth++;
      else if (token === '}' && !--depth) return found;
      found.push(token);
    }
  }

  /** The tokens between `[` and `]`, or none. */
  #option() {
    this.#skipSpace();
    if (this.#left.at(-1) !== '[') return;
    this.#left.pop();
    const found = [];
    for (let depth = 0; ;) {
      const token = this.#left.pop();
      if (token === undefined) throw new TexError("Unexpected end of input in a macro argument, expected ']'");
      if (token === '{') depth++;
      if (token === '}') depth--;
      if (token === ']' && depth <= 0) return found;
      found.push(token);
    }
  }

  #word(command) { return this.#argument(command).join('').trim(); }

  /** A length such as `1em`, in ems. */
  #size(text) {
    const [, number, unit] = /^\s*([+-]?\s*(?:\d+\.?\d*|\.\d+))\s*([a-z]{2})/.exec(text) ?? [];
    const one = { em: 1, ex: 0.431, mu: 1 / 18, pt: 0.1, px: 0.075, mm: 0.2845, cm: 2.845, in: 7.227, bp: 0.1004, pc: 1.2, dd: 0.107, cc: 1.284, sp: 0 }[unit];
    if (one === undefined) throw new TexError(`Invalid size: '${text}'`);
    return Number(number.replace(/\s/g, '')) * one;
  }

  /** A length without braces, as after \kern. */
  #bareSize() {
    let text = '';
    this.#skipSpace();
    if (this.#left.at(-1) === '{') return this.#size(this.#word('\\kern'));
    while (this.#left.length && !/[a-z]{2}$/.test(text)) text += this.#left.pop();
    return this.#size(text);
  }

  #color(command) {
    const text = this.#word(command);
    if (!/^(#?[\da-f]{3,4}|#?[\da-f]{6}|#?[\da-f]{8}|[a-z]+)$/i.test(text)) throw new TexError(`Invalid color: '${text}'`);
    return /^([\da-f]{6})$/i.test(text) ? '#' + text : text;
  }

  /** Reads these tokens with the same names and fonts. */
  #inside(list, read = () => this.#row()) {
    const left = this.#left;
    this.#left = [...list].reverse();
    try {
      const found = read();
      const more = this.#peek();
      if (more !== undefined) throw new TexError(`Expected 'EOF', got '${more}'`);
      return found;
    } finally {
      this.#left = left;
    }
  }

  #group(command) {
    const next = this.#peek();
    if (next === undefined || next === '}' || next === '&') throw new TexError(`Expected group as argument to '${command}'`);
    // A command without braces takes its own arguments along.
    return next === '{' ? this.#inside(this.#argument(command)) : this.#atom(this.#take());
  }

  #with(font, read) {
    const before = this.#font;
    this.#font = font;
    try { return read(); } finally { this.#font = before; }
  }

  // The tree.

  whole() {
    const lines = [{ cells: [this.#row()] }];
    while (this.#peek()?.match(/^\\(\\|cr|newline)$/)) {
      this.#take();
      this.#skipSpace();
      if (this.#left.at(-1) === '[') lines.at(-1).gap = this.#size(this.#option().join(''));
      lines.push({ cells: [this.#row()] });
    }
    const more = this.#take();
    if (more !== undefined) throw new TexError(`Expected 'EOF', got '${more}'`);
    const found = lines.length === 1 ? lines[0].cells[0] : { k: 'table', kind: 'gathered', align: 'c', rows: lines, style: 0 };
    return this.tag === undefined ? found : { k: 'tagged', body: found, tag: this.tag };
  }

  static ends = new Set([undefined, '}', '&', '\\\\', '\\cr', '\\newline', '\\right', '\\end', '\\middle']);

  /** Everything up to the end of a group or a cell. */
  #row(goesOn) {
    if (++this.#depth > DEEPEST) throw new TexError('The formula is nested too deeply.');
    const items = [], font = this.#font, inner = this.#depth > 1;
    if (inner) this.#names.push(new Map());
    for (;;) {
      const token = this.#peek();
      if (Reader.ends.has(token)) {
        if (token !== '\\middle' || !goesOn) break;
        this.#take();
        items.push(sign(this.#fence(), 'open', { grows: true, middle: true }));
        continue;
      }
      this.#take();
      const name = token.length > 1 && token[0] === '\\' ? token.slice(1) : undefined;
      const rest = name && this.#rest(name);
      if (rest) {
        items.push(rest);
        break;
      }
      if (name && Object.hasOwn(BETWEEN, name)) {
        const { ...how } = BETWEEN[name];
        items.splice(0, items.length, { k: 'frac', top: row(items.slice()), bottom: this.#row(), ...how });
        break;
      }
      const item = this.#scripts(token);
      // Digits stand together as one number.
      const last = items.at(-1);
      if (item?.kind === 'num' && last?.kind === 'num') last.text += item.text;
      else if (item) items.push(item);
    }
    if (inner) this.#names.pop();
    this.#font = font;
    this.#depth--;
    return row(items);
  }

  /** Commands that count until the group ends. */
  #rest(name) {
    if (Object.hasOwn(STYLES, name)) return { k: 'style', style: STYLES[name], body: this.#row(true) };
    if (Object.hasOwn(SIZES, name)) return { k: 'style', scale: SIZES[name], body: this.#row(true) };
    if (Object.hasOwn(REST_FONTS, name)) {
      this.#font = REST_FONTS[name];
      return this.#row(true);
    }
    if (name === 'color') return { k: 'color', color: this.#color('\\color'), body: this.#row(true) };
  }

  /** One thing with what stands above and below it on its right. */
  #scripts(token) {
    let base = '^_\''.includes(token) ? { k: 'row', items: [] } : this.#atom(token), sub, sup, primes = '';
    if (base?.k !== 'row' || base.items.length) token = undefined;
    for (;;) {
      const next = token ?? this.#peek();
      if (token === undefined && ['^', '_', "'", '\\limits', '\\nolimits'].includes(next)) this.#take();
      token = undefined;
      if (next === "'") primes += '′';
      else if (next === '\\limits' || next === '\\nolimits') {
        if (!base) throw new TexError('Limit controls must follow a math operator');
        base = { ...base, limits: next === '\\limits', forced: true };
      } else if (next === '^') {
        if (sup) throw new TexError('Double superscript');
        sup = this.#group('^');
      } else if (next === '_') {
        if (sub) throw new TexError('Double subscript');
        sub = this.#group('_');
      } else break;
    }
    if (primes) sup = row([sign(primes.length < 4 ? ['', '′', '″', '‴'][primes.length] : primes, 'ord', { prime: true }), ...sup ? [sup] : []]);
    if (!sub && !sup) return base;
    return { k: 'script', base: base ?? { k: 'row', items: [] }, ...sub && { sub }, ...sup && { sup } };
  }

  #letter(text) {
    const font = this.#font;
    if (/^\d$/.test(text)) return sign(font ? letter(text, font === 'bi' ? 'bf' : font) : text, 'num');
    if (!font || font === 'it') return sign(text, 'var');
    if (font === 'rm') return sign(text, 'ord');
    return sign(letter(text, font), 'ord');
  }

  #atom(token) {
    if (token === '{') {
      this.#left.push(token);
      const found = this.#inside(this.#argument('{'));
      return found.k === 'row' ? found : { k: 'row', items: [found] };
    }
    if (token === '~') return { k: 'space', width: 0.25 };
    if (token === '$') throw new TexError("Can't use function '$' in math mode");
    if (token === '#') throw new TexError("Expected 'EOF', got '#'");
    if (token.length > 1 && token[0] === '\\') return this.#command(token.slice(1), token);
    if (PLAIN.has(token)) {
      // A comma between digits belongs to a number only if somebody says so.
      const [text, kind] = PLAIN.get(token);
      if (token === '.' && /^\d$/.test(this.#left.at(-1) ?? '')) return sign('.', 'num');
      return sign(text, kind);
    }
    if (/^[a-zA-Z\d]$/.test(token)) return this.#letter(token);
    for (const [text, kind] of SYMBOLS.values()) if (text === token) return kind === 'var' ? this.#letter(text) : this.#symbol(text, kind);
    return sign(token, /\p{L}/u.test(token) ? 'text' : 'ord');
  }

  #symbol(text, kind) {
    if (kind === 'op') return sign(text, 'op', { large: true, limits: true });
    if (kind === 'int') return sign(text, 'op', { large: true, limits: false });
    // Bold is the only other look that a sign has.
    return sign(['bf', 'bi'].includes(this.#font) ? letter(text, 'bf') : text, kind);
  }

  #fence() {
    const token = this.#take(), text = token === undefined ? undefined : fence(token);
    if (text === undefined) throw new TexError(token ? `Invalid delimiter '${token}'` : 'Missing delimiter');
    return text;
  }

  #command(name, token) {
    const has = names => Object.hasOwn(names, name);
    if (SPACES.has(name)) return { k: 'space', width: SPACES.get(name) };
    if (SYMBOLS.has(name)) {
      const [text, kind] = SYMBOLS.get(name);
      return kind === 'var' ? this.#letter(text) : this.#symbol(text, kind);
    }
    const known = functionOf(name);
    if (known) return sign(known.text, 'op', { name: true, limits: known.limits });
    if (has(FONTS)) return this.#with(FONTS[name], () => ({ k: 'row', items: [this.#group(token)].flat() }));
    if (has(TEXTS)) return this.#text(this.#argument(token), TEXTS[name]);
    if (has(FRACTIONS)) {
      if (name === 'cfrac') this.#option();
      return { k: 'frac', top: this.#group(token), bottom: this.#group(token), ...FRACTIONS[name] };
    }
    if (ACCENTS.has(name)) {
      const [mark, grows] = ACCENTS.get(name);
      return { k: 'accent', mark, grows, base: this.#group(token), ...name === 'overbrace' || name === 'overbracket' ? { kind: 'op', limits: true } : {} };
    }
    if (BELOW.has(name)) {
      const [mark, grows] = BELOW.get(name);
      return { k: 'accent', below: true, mark, grows, base: this.#group(token), ...name === 'underbrace' || name === 'underbracket' ? { kind: 'op', limits: true } : {} };
    }
    if (ARROWS.has(name)) {
      const below = this.#option();
      return { k: 'arrow', mark: ARROWS.get(name), ...below && { below: this.#inside(below) }, above: this.#group(token) };
    }
    if (has(CLASSES)) return { k: 'class', kind: CLASSES[name], ...name === 'mathop' && { limits: true }, body: this.#group(token) };
    const [, size, side] = /^(bigg?|Bigg?)([lrm]?)$/.exec(name) ?? [];
    if (size) return sign(this.#fence(), { l: 'open', r: 'close', m: 'rel' }[side] ?? 'ord', { size: BIG[size] });
    switch (name) {
      case 'left': return this.#between();
      case 'begin': return this.#environment(this.#word(token));
      case 'sqrt': {
        const degree = this.#option();
        return { k: 'root', body: this.#group(token), ...degree && { degree: this.#inside(degree) } };
      }
      case 'overset': case 'underset': {
        const mark = this.#group(token), base = this.#group(token);
        return { k: 'script', base: { k: 'class', kind: 'op', body: base, limits: true }, always: true, kind: kindOf(base), [name === 'overset' ? 'sup' : 'sub']: mark };
      }
      case 'genfrac': {
        const [left, right] = [0, 1].map(() => { const [part = '.'] = this.#argument(token); return fence(part); });
        const bar = this.#word(token), style = this.#word(token);
        return { k: 'frac', left, right, ...bar && { bar: this.#size(bar) }, ...style && { style: Number(style) }, top: this.#group(token), bottom: this.#group(token) };
      }
      case 'operatorname': case 'operatornamewithlimits': {
        const limits = this.#has('*') || name !== 'operatorname';
        return { k: 'class', kind: 'op', limits, body: this.#with('rm', () => this.#group(token)) };
      }
      case 'not': {
        const next = this.#group(token), joined = next.k === 'sign' ? (next.text + '\u0338').normalize('NFC') : undefined;
        if (!joined) throw new TexError("Expected a symbol after '\\not'");
        return { ...next, text: joined };
      }
      case 'textcolor': return { k: 'color', color: this.#color(token), body: this.#group(token) };
      case 'colorbox': return { k: 'color', back: this.#color(token), body: this.#text(this.#argument(token), '') };
      case 'fcolorbox': return { k: 'color', border: this.#color(token), back: this.#color(token), body: this.#text(this.#argument(token), '') };
      case 'boxed': return { k: 'box', kind: 'frame', body: { k: 'style', style: 0, body: this.#group(token) } };
      case 'fbox': return { k: 'box', kind: 'frame', body: this.#text(this.#argument(token), '') };
      case 'cancel': case 'bcancel': case 'xcancel': return { k: 'box', kind: name, body: this.#group(token) };
      case 'sout': return { k: 'box', kind: name, body: this.#text(this.#argument(token), '') };
      case 'vcenter': return this.#group(token);
      case 'underbar': return { k: 'accent', below: true, mark: '_', grows: true, base: this.#group(token) };
      case 'verb': {
        this.#has('*');
        const end = this.#left.pop(), found = [];
        for (let next; (next = this.#left.pop()) !== end;) {
          if (next === undefined) throw new TexError('\\verb ended by end of line instead of matching delimiter');
          found.push(next);
        }
        return { k: 'text', text: found.join(''), font: 'tt' };
      }
      case 'phantom': return { k: 'phantom', body: this.#group(token) };
      case 'hphantom': return { k: 'phantom', flat: true, body: this.#group(token) };
      case 'vphantom': return { k: 'phantom', narrow: true, body: this.#group(token) };
      case 'mathstrut': case 'strut': return { k: 'phantom', narrow: true, body: sign('(', 'open') };
      case 'smash': {
        this.#option();
        return { k: 'phantom', flat: true, shown: true, body: this.#group(token) };
      }
      case 'mathllap': case 'mathrlap': case 'mathclap': return { k: 'phantom', narrow: true, shown: true, side: name[4], body: this.#group(token) };
      case 'llap': case 'rlap': case 'clap': return { k: 'phantom', narrow: true, shown: true, side: name[0], body: this.#text(this.#argument(token), '') };
      case 'raisebox': return { k: 'raise', height: this.#size(this.#word(token)), body: this.#text(this.#argument(token), '') };
      case 'hspace': this.#has('*'); return { k: 'space', width: this.#size(this.#word(token)) };
      case 'kern': case 'mkern': case 'hskip': case 'mskip': case 'mspace': return { k: 'space', width: this.#bareSize() };
      case 'rule': this.#option(); return { k: 'rule', width: this.#size(this.#word(token)), height: this.#size(this.#word(token)) };
      case 'mathchoice': return { k: 'choice', all: [0, 1, 2, 3].map(() => this.#group(token)) };
      case 'tag': {
        const plain = this.#has('*'), text = this.#text(this.#argument(token), '');
        this.tag = plain ? text : row([{ k: 'text', text: '(' }, text, { k: 'text', text: ')' }]);
        return;
      }
      case 'label': this.#argument(token); return;
      case 'nonumber': case 'notag': this.plain = true; return;
      case 'href': this.#argument(token); return this.#group(token);
      case 'url': return { k: 'text', text: this.#argument(token).join(''), font: 'tt' };
      case 'char': return this.#character();
      case 'newcommand': case 'renewcommand': case 'providecommand': case 'def': case 'gdef': case 'DeclareMathOperator': return void this.#define(name);
      case 'let': {
        const own = this.#name();
        if (this.#left.at(-1) === '=') this.#left.pop();
        const other = this.#left.pop();
        this.#names.at(-1).set(own, this.#known(other) ?? { body: [other], count: 0 });
        return;
      }
      case 'relax': case 'allowbreak': case 'nobreak': case 'limits': case 'nolimits': case 'global': case 'long': return;
    }
    throw new TexError(`Undefined control sequence: ${token}`);
  }

  #character() {
    let text = '';
    this.#skipSpace();
    while (/^['"`\da-fA-F]$/.test(this.#left.at(-1) ?? '')) text += this.#left.pop();
    const code = text[0] === '"' ? parseInt(text.slice(1), 16) : text[0] === "'" ? parseInt(text.slice(1), 8) : text[0] === '`' ? text.codePointAt(1) : parseInt(text, 10);
    if (!(code > 0x1F && code < 0x110000)) throw new TexError('\\char with a code point out of range');
    return sign(String.fromCodePoint(code), 'ord');
  }

  #name() {
    this.#skipSpace();
    const found = this.#left.at(-1) === '{' ? this.#argument('\\newcommand').filter(token => token !== ' ') : [this.#left.pop()];
    if (found.length !== 1 || found[0]?.[0] !== '\\') throw new TexError('Expected a control sequence');
    return found[0];
  }

  /** Remembers a macro until the group ends. */
  #define(how) {
    if (how === 'DeclareMathOperator') {
      const limits = this.#has('*'), name = this.#name();
      this.#names.at(-1).set(name, { count: 0, body: ['\\operatorname', ...limits ? ['*'] : [], '{', ...this.#argument(name), '}'] });
      return;
    }
    const name = this.#name();
    let count = 0, first;
    if (how.endsWith('def')) {
      while (this.#left.length && this.#left.at(-1) !== '{') if (/^\d$/.test(this.#left.pop())) count++;
    } else {
      count = Number(this.#option()?.join('') ?? 0);
      if (!(count >= 0 && count < 10)) throw new TexError('Invalid number of arguments');
      first = this.#option();
    }
    this.#names[how === 'gdef' ? 1 : this.#names.length - 1].set(name, { body: this.#argument(name), count, first });
  }

  /** The letters of a text, where spaces count. A formula can stand between. */
  #text(list, font) {
    const items = [];
    const add = text => {
      const last = items.at(-1);
      if (last?.k === 'text' && last.font === font) last.text += text;
      else items.push({ k: 'text', text, ...font && { font } });
    };
    const left = this.#left;
    this.#left = [...list].reverse();
    try {
      for (let token; (token = this.#take(true)) !== undefined;) {
        const name = token.length > 1 ? token.slice(1) : undefined;
        if (token === '$' || token === '\\(') {
          const formula = [];
          for (let next; (next = this.#left.pop()) !== undefined && next !== '$' && next !== '\\)';) formula.push(next);
          items.push({ k: 'style', style: 1, body: this.#with(undefined, () => this.#inside(formula)) });
        } else if (token === '{') {
          this.#left.push(token);
          items.push(this.#text(this.#argument('{'), font));
        } else if (name === undefined) add(token === '~' ? '\u00A0' : token);
        else if (Object.hasOwn(TEXTS, name)) items.push(this.#text(this.#argument(token), TEXTS[name] || font));
        else if (Object.hasOwn(TEXT_ACCENTS, name)) {
          const [base = '', ...more] = [...this.#argument(token).join('')];
          add((base.replace('\\', '') + TEXT_ACCENTS[name]).normalize('NFC') + more.join(''));
        } else if (name === 'textcolor') items.push({ k: 'color', color: this.#color(token), body: this.#text(this.#argument(token), font) });
        else if (SPACES.has(name)) items.push({ k: 'space', width: SPACES.get(name) });
        else if (SYMBOLS.has(name)) add(SYMBOLS.get(name)[0]);
        else throw new TexError(`Undefined control sequence: ${token}`);
      }
    } finally {
      this.#left = left;
    }
    return row(items);
  }

  /** What stands between \left and \right. */
  #between() {
    const left = this.#fence(), body = this.#row(true);
    if (!this.#has('\\right')) throw new TexError(`Expected '\\right', got '${this.#peek() ?? 'EOF'}'`);
    return { k: 'fence', left, right: this.#fence(), body };
  }

  #environment(whole) {
    const name = whole.replace(/\*$/, ''), about = Object.hasOwn(TABLES, name) ? TABLES[name] : undefined;
    if (!about) throw new TexError(`No such environment: ${whole}`);
    const starred = whole !== name, { left, right, kind = 'usual', style, numbered, columns, counted } = about;
    let align = about.align ?? 'rl';
    const bars = [];
    if (columns) {
      align = '';
      for (const token of this.#argument('\\begin{array}')) {
        if (/^[lcr]$/.test(token)) align += token;
        else if (token === '|' || token === ':') bars.push({ at: align.length, ...token === ':' && { dashed: true } });
        else if (token !== ' ') throw new TexError(`Unknown column alignment: ${token}`);
      }
    } else if (counted) this.#argument('\\begin{alignat}');
    else if (starred && left !== undefined) align = this.#option()?.join('').trim() || align;
    const rows = [], lines = [], outer = { tag: this.tag, plain: this.plain };
    for (let cells = []; ;) {
      while (['\\hline', '\\hdashline'].includes(this.#peek())) lines.push({ at: rows.length, ...this.#take() === '\\hdashline' && { dashed: true } });
      this.tag = this.plain = undefined;
      for (;;) {
        const cell = this.#row();
        // A sign at the start stands behind what is in the column before.
        const follows = kind === 'aligned' && cells.length % align.length === 1;
        cells.push(follows ? { k: 'row', items: [{ k: 'row', items: [] }, ...cell.k === 'row' ? cell.items : [cell]] } : cell);
        if (!this.#has('&')) break;
      }
      const end = this.#take();
      const done = { cells };
      const isLast = end === '\\end', isEmpty = cells.length === 1 && cells[0].k === 'row' && !cells[0].items.length;
      if (end === '\\\\' || end === '\\cr' || end === '\\newline') {
        this.#has('*');
        this.#skipSpace();
        if (this.#left.at(-1) === '[') done.gap = this.#size(this.#option().join(''));
      } else if (!isLast) throw new TexError(`Expected & or \\\\ or \\cr or \\end, got '${end ?? 'EOF'}'`);
      if (this.tag !== undefined) done.tag = this.tag;
      else if (numbered && numbered !== 'once' && !starred && !this.plain && this.number && !(isLast && isEmpty)) done.tag = { k: 'text', text: `(${this.number()})` };
      if (!(isLast && isEmpty && (rows.length || lines.length))) rows.push(done);
      cells = [];
      if (isLast) break;
    }
    const closed = this.#word('\\end');
    if (closed !== whole) throw new TexError(`Mismatch: \\begin{${whole}} matched by \\end{${closed}}`);
    if (numbered === 'once' && !starred && this.number && rows.length) rows.at(-1).tag ??= { k: 'text', text: `(${this.number()})` };
    Object.assign(this, outer);
    const table = { k: 'table', kind, align, rows, ...bars.length && { bars }, ...lines.length && { lines }, style: style ?? (['aligned', 'gathered'].includes(kind) ? 0 : 1) };
    return left || right ? { k: 'fence', left, right, body: table } : table;
  }
}

/** The group that decides about the room around a part. */
export function kindOf(node) {
  if (node === undefined) return;
  if (node.kind && !['frame', 'cancel', 'bcancel', 'xcancel', 'sout'].includes(node.kind) && node.k !== 'table') return ['var', 'num', 'text'].includes(node.kind) ? 'ord' : node.kind;
  switch (node.k) {
    case 'script': return node.always ? kindOf(node.base.body) : kindOf(node.base) ?? 'ord';
    case 'fence': case 'frac': return node.left === undefined && node.k === 'fence' ? 'ord' : node.k === 'fence' ? 'inner' : 'ord';
    case 'arrow': return 'rel';
    case 'color': case 'phantom': return node.body.k === 'row' ? 'ord' : kindOf(node.body);
    case 'space': return;
    default: return 'ord';
  }
}

// The room between two parts, in 18ths of an em. The second half of the list
// stays away in small text, as in TeX.
const THIN = 3 / 18, MEDIUM = 4 / 18, THICK = 5 / 18;
const ROOM = {
  ord: { op: THIN, bin: -MEDIUM, rel: -THICK, inner: -THIN },
  op: { ord: THIN, op: THIN, rel: -THICK, inner: -THIN },
  bin: { ord: -MEDIUM, op: -MEDIUM, open: -MEDIUM, inner: -MEDIUM },
  rel: { ord: -THICK, op: -THICK, open: -THICK, inner: -THICK },
  open: {},
  close: { op: THIN, bin: -MEDIUM, rel: -THICK, inner: -THIN },
  punct: { ord: -THIN, op: -THIN, rel: -THIN, open: -THIN, close: -THIN, punct: -THIN, inner: -THIN },
  inner: { ord: -THIN, op: THIN, bin: -MEDIUM, rel: -THICK, open: -THIN, punct: -THIN, inner: -THIN },
};

/**
 * Sets `gap`, the room before each part of a row, and the style of each part:
 * 0 in a line of its own, 1 in a text, 2 and 3 for small ones.
 */
export function arrange(node, style) {
  const small = style < 2 ? 2 : 3, next = (inner, own = style) => inner && arrange(inner, own);
  switch (node.k) {
    case 'row': {
      let before;
      const kinds = node.items.map(kindOf);
      for (const [i, item] of node.items.entries()) {
        next(item);
        let kind = kinds[i];
        if (kind === undefined) continue;
        // A sign between two others is one that stands between two terms.
        const after = kinds.slice(i + 1).find(kind => kind !== undefined);
        if (kind === 'bin' && (before === undefined || ['bin', 'op', 'rel', 'open', 'punct'].includes(before) || after === undefined || ['rel', 'close', 'punct'].includes(after))) kind = 'ord';
        const room = ROOM[before]?.[kind] ?? 0, gap = room < 0 ? style < 2 ? -room : 0 : room;
        if (gap) item.gap = gap;
        before = kind;
      }
      break;
    }
    case 'frac': {
      const own = node.style ?? style, part = own === 0 ? 1 : Math.min(3, Math.max(2, own + 1));
      node.style = own;
      next(node.top, part);
      next(node.bottom, part);
      break;
    }
    case 'root': next(node.body); next(node.degree, 3); break;
    case 'script':
      next(node.base);
      next(node.sub, small);
      next(node.sup, small);
      // Only in a line of its own there is room above and below a large sign.
      node.stacked = Boolean(node.always || limitsOf(node.base, style));
      break;
    case 'accent': next(node.base); break;
    case 'arrow': next(node.above, small); next(node.below, small); break;
    case 'fence': case 'class': case 'color': case 'box': case 'phantom': case 'raise': next(node.body); break;
    case 'style': next(node.body, node.style ?? style); break;
    case 'choice': {
      const own = node.all[style];
      delete node.all;
      Object.assign(node, { k: 'row', items: [own] });
      next(own);
      break;
    }
    case 'table':
      for (const { cells, tag } of node.rows) {
        for (const cell of cells) next(cell, node.style);
        next(tag, 1);
      }
      break;
    case 'tagged': next(node.body); next(node.tag, 1); break;
  }
  return node;
}

function limitsOf(base, style) {
  if (base.limits === undefined) return base.k === 'row' && base.items.length === 1 ? false : base.k === 'color' && limitsOf(base.body, style);
  if (base.k === 'accent') return base.limits;
  return base.limits && (style === 0 || base.forced);
}

/**
 * The tree of a formula. `macros` maps names to their texts, `globals` keeps
 * those that formulas define, and `number` gives the next number of an
 * equation. A mistake is a TexError.
 */
export function read(text, { display = false, macros, globals, number } = {}) {
  if (text.length > LONGEST) throw new TexError('The formula is too long.');
  const reader = new Reader(text, { macros, globals, number });
  return arrange(reader.whole(), display ? 0 : 1);
}
