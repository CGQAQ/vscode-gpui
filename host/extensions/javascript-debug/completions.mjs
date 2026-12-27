// What can follow a text in the console: parts of a value, or names that the
// code at this place knows.
import { isName } from './values.mjs';

const PAIRS = { ')': '(', ']': '[', '}': '{' };
const WORDS = ['await', 'class', 'const', 'delete', 'false', 'function', 'instanceof', 'let', 'new', 'null', 'this', 'throw', 'true', 'typeof', 'undefined', 'var', 'void'];

/** The expression that ends at a place, such as `a.b[0].c` in `if (a.b[0].c`. */
export function ownerBefore(text) {
  let at = text.length, needsDot = false;
  while (at > 0) {
    const c = text[at - 1];
    if (PAIRS[c]) {
      let depth = 0, i = at - 1;
      for (; i >= 0; i--) {
        if (text[i] === '"' || text[i] === "'" || text[i] === '`') i = text.lastIndexOf(text[i], i - 1);
        else if (PAIRS[text[i]]) depth++;
        else if ('([{'.includes(text[i]) && --depth === 0) break;
        if (i < 0) return;
      }
      if (i < 0) return;
      at = i;
      // `f(x)` and `a[0]` go on to the left, and `(x)` may.
      needsDot = false;
      continue;
    }
    if (/["'`]/.test(c) && at === text.length) {
      const start = text.lastIndexOf(c, at - 2);
      if (start < 0) return;
      at = start;
      break;
    }
    const [name] = /[\p{L}\p{N}_$#]+$/u.exec(text.slice(0, at)) ?? [];
    if (name) {
      if (needsDot) break;
      at -= name.length;
      needsDot = true;
      continue;
    }
    if (c === '.' && needsDot !== undefined) {
      at -= text[at - 2] === '?' ? 2 : 1;
      needsDot = false;
      continue;
    }
    break;
  }
  return text.slice(at).trim() || undefined;
}

/** Runs in the program: all names of an object and those that it inherits. */
const names = function () {
  const found = [];
  const seen = new Set();
  for (let object = this, level = 0; object !== null && object !== undefined && level < 20; object = Object.getPrototypeOf(object), level++) {
    for (const name of Object.getOwnPropertyNames(object)) {
      if (seen.has(name) || found.length > 3000 || (/^\d+$/.test(name) && found.length > 100)) continue;
      seen.add(name);
      let kind = 'property';
      try {
        const about = Object.getOwnPropertyDescriptor(object, name);
        kind = typeof about.value === 'function' ? /^class\b/.test(Function.prototype.toString.call(about.value)) ? 'class' : 'method' : 'property';
      } catch { /* A proxy may refuse. */ }
      found.push([name, kind, level]);
    }
  }
  return found;
};

async function namesOf(target, objectId) {
  const { result } = await target.channel.call('Runtime.callFunctionOn', { objectId, functionDeclaration: names.toString(), returnByValue: true, silent: true });
  return Array.isArray(result.value) ? result.value : [];
}

export async function completions(debug, { text, column, line = 1, frameId }) {
  const lines = text.split('\n'), before = [...lines.slice(0, line - 1), lines[line - 1].slice(0, column - 1)].join('\n');
  const [, inside, quote = '', part = ''] = /(\[)?(["']?)([\p{L}\p{N}_$#-]*)$/u.exec(before);
  const index = inside && (quote || !part), dot = !index && /\??\.$/.exec(before.slice(0, before.length - part.length));
  if (!index && quote) return { targets: [] };
  const start = column - part.length - (index ? quote.length + 1 : 0);
  if (index || dot) {
    const owner = ownerBefore(before.slice(0, before.length - part.length - (index ? quote.length + 1 : dot[0].length)));
    if (!owner) return { targets: [] };
    const { result, exceptionDetails, target } = await debug.run(frameId, `(${owner})`, { pure: true });
    if (exceptionDetails) return { targets: [] };
    let { objectId } = result;
    if (!objectId) {
      if (result.type === 'undefined' || result.subtype === 'null') return { targets: [] };
      ({ result: { objectId } } = await debug.run(frameId, `Object(${owner})`, { pure: true }));
    }
    const rows = objectId ? await namesOf(target, objectId) : [];
    return { targets: rows.filter(([name]) => index || isName(name)).map(([name, type, level], i) => ({
      label: index ? `[${/^\d+$/.test(name) ? name : JSON.stringify(name)}]` : name, type, start: start - 1, length: column - start,
      sortText: String(level).padStart(2, '0') + String(i).padStart(5, '0') })) };
  }
  const rows = [];
  const { target, frame } = await debug.run(frameId, '0', { pure: true });
  for (const [level, scope] of (frame?.call?.scopeChain ?? []).entries()) {
    if (scope.type === 'global') continue;
    const { result } = await target.channel.call('Runtime.getProperties', { objectId: scope.object.objectId, ownProperties: true });
    for (const { name, value } of result) rows.push([name, value?.type === 'function' ? 'function' : 'variable', level]);
  }
  const { result } = await target.channel.call('Runtime.evaluate', { expression: 'globalThis' });
  rows.push(...(await namesOf(target, result.objectId)).map(([name, type]) => [name, type === 'method' ? 'function' : type === 'class' ? 'class' : 'variable', 50]));
  if (!frame) {
    const { names: own = [] } = await target.channel.tell('Runtime.globalLexicalScopeNames', {}) ?? {};
    rows.push(...own.map(name => [name, 'variable', 0]));
  }
  rows.push(...WORDS.map(name => [name, 'keyword', 60]));
  const seen = new Set();
  return { targets: rows.filter(([name]) => isName(name) && !seen.has(name) && seen.add(name)).map(([name, type, level]) => ({
    label: name, type, start: start - 1, length: column - start, sortText: String(level).padStart(2, '0') + name })) };
}
