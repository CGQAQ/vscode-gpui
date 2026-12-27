// How values of a program look, and what is inside them.

const NAME = /^[\p{L}_$][\p{L}\p{N}_$]*$/u;
const LONGEST = 100;

export const isName = text => NAME.test(text);

/** The expression for a part of a value, if there is one. */
export function member(owner, name) {
  if (owner === undefined || /^\[\[.*]]$/.test(name) || name.startsWith('Symbol(')) return;
  if (NAME.test(name) || /^#[\p{L}_$]/u.test(name)) return owner ? owner + '.' + name : name;
  return /^(0|[1-9]\d*)$/.test(name) ? `${owner}[${name}]` : `${owner}[${JSON.stringify(name)}]`;
}

const quoted = text => `'${text.replaceAll('\\', '\\\\').replaceAll("'", "\\'").replaceAll('\n', '\\n').replaceAll('\r', '\\r').replaceAll('\t', '\\t')}'`;

const number = (value, hex) => hex && Number.isInteger(value) ? (value < 0 ? '-0x' : '0x') + Math.abs(value).toString(16) : String(value);

function functionName(text) {
  const [, name] = /^class\s*([\p{L}\p{N}_$]*)/u.exec(text) ?? [];
  if (name !== undefined) return 'class ' + (name || '(anonymous)');
  const line = text.replace(/^(async\s*)?(function\s*(\*?))\s*/, (_, wait = '', _word, star) => wait + star);
  const end = line.search(/=>|\{/);
  const head = (end < 0 ? line : line.slice(0, end)).trim().replace(/\s+/g, ' ');
  return ('ƒ ' + (head.length > LONGEST ? head.slice(0, LONGEST) + '…' : head)).trimEnd();
}

/** A value inside of another one. The protocol sends only a short form. */
function small({ type, subtype, value, valuePreview }) {
  if (valuePreview) return preview(valuePreview);
  if (type === 'string') return quoted(value ?? '');
  if (type === 'function') return value ? functionName(value) : 'ƒ';
  if (type === 'accessor') return '(...)';
  if (type === 'object' && !subtype && value === 'Object') return '{…}';
  if (subtype === 'error') return (value ?? '').split('\n')[0];
  return value ?? type;
}

function joined(parts, more) {
  const shown = [];
  let length = 0;
  for (const part of parts) {
    length += part.length + 2;
    if (length > LONGEST && shown.length) {
      more = true;
      break;
    }
    shown.push(part);
  }
  return shown.join(', ') + (more ? (shown.length ? ', …' : '…') : '');
}

function preview({ subtype, description = '', properties = [], entries, overflow }) {
  const kind = description === 'Object' ? '' : description + ' ';
  if (entries) {
    const parts = entries.map(({ key, value }) => (key ? preview2(key) + ' => ' : '') + preview2(value));
    return `${kind}{${joined(parts, overflow)}}`;
  }
  if (subtype === 'array' || subtype === 'typedarray') {
    const count = /\((\d+)\)$/.exec(description)?.[1] ?? '';
    const parts = properties.map(row => /^\d+$/.test(row.name) ? small(row) : `${row.name}: ${small(row)}`);
    return `${subtype === 'array' && /^Array\(/.test(description) ? `(${count})` : description} [${joined(parts, overflow)}]`;
  }
  if (['error', 'regexp', 'date', 'node'].includes(subtype)) return description;
  if (subtype === 'promise') {
    const state = properties.find(row => row.name === '[[PromiseState]]')?.value;
    const result = properties.find(row => row.name === '[[PromiseResult]]');
    return `Promise {${state === 'pending' ? '<pending>' : (state === 'rejected' ? '<rejected> ' : '') + (result ? small(result) : '')}}`;
  }
  const parts = properties.map(row => `${NAME.test(row.name) || row.name.startsWith('#') ? row.name : quoted(row.name)}: ${small(row)}`);
  return `${kind}{${joined(parts, overflow)}}`;
}

// A key or a value of a map comes as a whole preview.
const preview2 = value => value.type === 'object' || value.type === 'function'
  ? value.type === 'function' ? functionName(value.description ?? '') : preview(value)
  : small({ ...value, value: value.description });

/** The text for a value, `raw` for strings without quotes. */
export function describe(remote, { raw, hex } = {}) {
  const { type, subtype, value, description, unserializableValue } = remote;
  if (type === 'undefined') return 'undefined';
  if (subtype === 'null') return 'null';
  if (type === 'string') return raw ? value : quoted(value);
  if (type === 'number') return unserializableValue ?? number(value, hex);
  if (type === 'bigint') return unserializableValue ?? description;
  if (type === 'boolean') return String(value);
  if (type === 'symbol') return description;
  if (type === 'function') return functionName(description ?? '');
  if (subtype === 'error') return description;
  return remote.preview ? preview(remote.preview) : description ?? type;
}

/** What the types of values are called. */
export const kindOf = ({ type, subtype, className }) => subtype === 'null' ? 'null' : type === 'object' && className ? className : type;

/** The number of parts of an array, whose parts the window asks for in pieces. */
export function lengthOf({ subtype, description }) {
  const count = (subtype === 'array' || subtype === 'typedarray') && Number(/\((\d+)\)$/.exec(description ?? '')?.[1]);
  return count > 100 ? count : undefined;
}

// These run in the program.
const slice = function (start, count) {
  const part = { __proto__: null };
  for (let i = start; i < start + count; i++) if (i in this) part[i] = this[i];
  return part;
};
const read = function (name) { return this[name]; };
const readSymbol = read;
const write = function (name, value) { this[name] = value; return value; };

export const functions = Object.fromEntries(Object.entries({ slice, read, readSymbol, write }).map(([name, code]) => [name, code.toString()]));

/** Runs in the program: a value as code that can be pasted, as far as that goes. */
export const copyText = (function () {
  const seen = new Set();
  const write = (value, space) => {
    if (typeof value === 'string') return JSON.stringify(value);
    if (typeof value === 'bigint') return value + 'n';
    if (typeof value === 'function') return String(value);
    if (typeof value !== 'object' || value === null) return String(value);
    if (value instanceof Date || value instanceof RegExp) return String(value instanceof Date ? value.toISOString() : value);
    if (value instanceof Error) return value.stack || String(value);
    if (seen.has(value)) return '[Circular]';
    seen.add(value);
    const inner = space + '  ';
    const list = (open, rows, close) => rows.length ? open + '\n' + rows.map(row => inner + row + ',\n').join('') + space + close : open + close;
    let text;
    if (Array.isArray(value)) text = list('[', value.map(item => write(item, inner)), ']');
    else if (value instanceof Map) text = 'new Map(' + list('[', [...value].map(([key, item]) => '[' + write(key, inner) + ', ' + write(item, inner) + ']'), ']') + ')';
    else if (value instanceof Set) text = 'new Set(' + list('[', [...value].map(item => write(item, inner)), ']') + ')';
    else text = list('{', Object.keys(value).map(key => (/^[\p{L}_$][\p{L}\p{N}_$]*$/u.test(key) ? key : JSON.stringify(key)) + ': ' + write(value[key], inner)), '}');
    seen.delete(value);
    return text;
  };
  return write(this, '');
}).toString();

/** The value of the protocol for an argument of a call. */
export const argument = ({ objectId, unserializableValue, value }) =>
  objectId ? { objectId } : unserializableValue ? { unserializableValue } : { value };

const rank = ({ name, symbol, inside }) => inside ? 4 : symbol ? 3 : name.startsWith('#') ? 2 : /^\d+$/.test(name) ? 0 : 1;

/**
 * The parts of an object: `{ name, value | get, writable, … }`. `filter`, `start`
 * and `count` choose some of a long array.
 */
export async function parts(channel, objectId, { filter, start = 0, count = 0 } = {}) {
  const options = { ownProperties: true, generatePreview: true };
  let from = objectId;
  if (filter === 'indexed') {
    const { result } = await channel.call('Runtime.callFunctionOn', { objectId, functionDeclaration: functions.slice,
      arguments: [{ value: start }, { value: count || 1e4 }], objectGroup: 'paused' });
    from = result.objectId;
  }
  const { result, internalProperties = [], privateProperties = [], exceptionDetails } = await channel.call('Runtime.getProperties',
    { objectId: from, ...options, ...filter === 'named' && { nonIndexedPropertiesOnly: true } });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  const rows = [...result, ...privateProperties].map(row => ({
    name: row.name, symbol: row.symbol, value: row.value, get: !row.value && row.get?.type === 'function' ? row.get : undefined,
    // A `const` that the program hasn't come to has nothing.
    other: row.value || row.get?.type === 'function' ? undefined : row.set?.type === 'function' ? 'write-only' : '<value unavailable>', hidden: row.enumerable === false, writable: row.writable !== false,
  })).filter(row => row.value || row.get || row.other);
  if (filter === 'indexed') return rows.sort((a, b) => a.name - b.name);
  const inside = internalProperties.filter(row => row.value).map(row => ({ name: row.name, value: row.value, inside: true }));
  const place = new Map([...rows, ...inside].map((row, i) => [row, i]));
  return [...place.keys()].sort((a, b) => rank(a) - rank(b) || (rank(a) ? place.get(a) - place.get(b) : a.name - b.name));
}

/** The text that `console.log` and its relatives write, with `%s` and the like filled in. */
export function format(args) {
  const [first, ...rest] = args;
  if (first?.type !== 'string') return args.map(arg => describe(arg, { raw: true })).join(' ');
  let next = 0;
  const text = first.value.replace(/%[sdifjoOc%]/g, sign => {
    if (sign === '%%') return '%';
    if (next >= rest.length) return sign;
    const arg = rest[next++];
    switch (sign[1]) {
      case 's': return describe(arg, { raw: true });
      case 'd': case 'i': case 'f': {
        const value = arg.type === 'number' ? Number(arg.unserializableValue ?? arg.value) : Number(arg.value);
        return String(sign[1] === 'i' ? Math.trunc(value) : value);
      }
      case 'c': return colors(String(arg.value ?? ''));
      default: return describe(arg);
    }
  });
  const colored = /\x1b\[/.test(text) ? '\x1b[0m' : '';
  return [text + colored, ...rest.slice(next).map(arg => describe(arg, { raw: true }))].join(' ');
}

const COLORS = { black: 30, red: 31, green: 32, yellow: 33, blue: 34, magenta: 35, cyan: 36, white: 37, gray: 90, grey: 90 };

function color(value, ground) {
  if (COLORS[value]) return COLORS[value] + ground;
  const long = value.replace(/^#(.)(.)(.)$/, '#$1$1$2$2$3$3');
  const parts = /^#[\da-f]{6}/i.test(long) ? [1, 3, 5].map(i => parseInt(long.slice(i, i + 2), 16))
    : /^rgba?\((\d+)[\s,]+(\d+)[\s,]+(\d+)/.exec(value)?.slice(1);
  return parts && `${38 + ground};2;${parts.join(';')}`;
}

/** The styles of a console as codes of a terminal. */
function colors(css) {
  const codes = ['0'];
  for (const rule of css.split(';')) {
    const [name, value = ''] = rule.split(/:(.*)/s).map(part => part.trim().toLowerCase());
    if (name === 'color') codes.push(color(value, 0));
    if (name === 'background' || name === 'background-color') codes.push(color(value, 10));
    if (name === 'font-weight' && (value === 'bold' || value >= 600)) codes.push('1');
    if (name === 'font-style' && value === 'italic') codes.push('3');
    if (name.startsWith('text-decoration') && value.includes('underline')) codes.push('4');
  }
  return `\x1b[${codes.filter(Boolean).join(';')}m`;
}
