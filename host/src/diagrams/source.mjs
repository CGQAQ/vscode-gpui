// What all kinds of diagrams have in common in their text.

/** A mistake in a diagram, with the number of its line. */
export class Mistake extends Error {
  constructor(message, line) {
    super(line ? `Line ${line}: ${message}` : message);
    this.name = 'Mistake';
  }
}

/** The settings of a text like `{ theme: 'dark', "a": { b: 1 } }`. */
export function loose(text) {
  let at = 0;
  const space = () => { while (/[\s,]/.test(text[at] ?? '')) at++; };
  const word = () => {
    const quoted = text[at];
    if (quoted === '"' || quoted === "'") {
      let value = '';
      for (at++; at < text.length && text[at] !== quoted; at++) value += text[at] === '\\' ? text[++at] : text[at];
      at++;
      return value;
    }
    const found = /^[^\s,:{}[\]]+(?:[ \t]+[^\s,:{}[\]]+)*/.exec(text.slice(at))?.[0] ?? '';
    at += found.length;
    return found === 'true' ? true : found === 'false' ? false : found && Number.isFinite(Number(found)) ? Number(found) : found;
  };
  const value = depth => {
    space();
    if (depth > 12) return null;
    if (text[at] === '{') {
      const all = {};
      for (at++; ;) {
        space();
        if (at >= text.length || text[at] === '}') break;
        const from = at, key = String(word());
        space();
        if (text[at] === ':') at++;
        const own = value(depth + 1);
        if (key !== '__proto__') all[key] = own;
        if (at === from) at++;
      }
      at++;
      return all;
    }
    if (text[at] === '[') {
      const all = [];
      for (at++; ;) {
        space();
        if (at >= text.length || text[at] === ']') break;
        const from = at;
        all.push(value(depth + 1));
        if (at === from) at++;
      }
      at++;
      return all;
    }
    return word();
  };
  return value(0);
}

/** Lines of `name: value`, with deeper ones further to the right. */
export function outline(text) {
  const all = {}, open = [{ deep: -1, all }];
  for (const line of text.split('\n')) {
    const [, space, key, value] = /^(\s*)["']?([\w.-]+)["']?\s*:\s*(.*?)\s*$/.exec(line) ?? [];
    if (!key || key === '__proto__') continue;
    while (open.at(-1).deep >= space.length) open.pop();
    const inside = open.at(-1).all;
    if (value) inside[key] = /^[[{"']/.test(value) ? loose(value) : /^(true|false)$/.test(value) ? value === 'true' : value !== '' && Number.isFinite(Number(value)) ? Number(value) : value.replace(/\s+#.*$/, '');
    else open.push({ deep: space.length, all: inside[key] = {} });
  }
  return all;
}

function merge(into, from) {
  for (const [key, value] of Object.entries(from ?? {})) {
    if (key === '__proto__') continue;
    into[key] = value && typeof value === 'object' && !Array.isArray(value) ? merge({ ...into[key] }, value) : value;
  }
  return into;
}

/**
 * The lines of a diagram without settings and comments, but with their
 * numbers, and those settings.
 */
export function read(source) {
  let text = source.replace(/\r\n?/g, '\n').replace(/^\ufeff/, '');
  const settings = {};
  let title = '';
  const blank = part => part.replace(/[^\n]/g, '');
  text = text.replace(/^\s*---[ \t]*\n([\s\S]*?)\n[ \t]*---[ \t]*(?=\n|$)/, (all, front) => {
    const own = outline(front);
    if (typeof own.title === 'string' || typeof own.title === 'number') title = String(own.title);
    merge(settings, own.config);
    return blank(all);
  });
  text = text.replace(/%%\{\s*(?:init|initialize)\s*:?([\s\S]*?)\}%%/g, (all, own) => {
    const found = loose(own.trim());
    if (found && typeof found === 'object') merge(settings, found.config ? { ...found, ...found.config } : found);
    return blank(all);
  }).replace(/%%\{\s*wrap\s*\}%%/g, () => { settings.wrap = true; return ''; });
  const lines = [];
  let description = '', name = '', inside = false;
  text.split('\n').forEach((line, index) => {
    if (inside) {
      if (/\}/.test(line)) inside = false;
      description += ` ${line.replace(/\}.*/, '').trim()}`;
      return;
    }
    const plain = line.replace(/^\s*%%(?!\{).*$/, '').replace(/\s%%(?!\{)[^"]*$/, '');
    if (!plain.trim()) return;
    const [, key, open, value] = /^\s*acc(Title|Descr)\s*([:{])\s*(.*)$/.exec(plain) ?? [];
    if (key === 'Title') name = value.trim();
    else if (key) {
      inside = open === '{' && !value.includes('}');
      description = value.replace(/\}.*/, '').trim();
    } else lines.push({ text: plain, number: index + 1 });
  });
  return { lines, settings, title, name, description: description.trim() };
}

/** The indentation of a line. */
export const depth = text => /^\s*/.exec(text)[0].replace(/\t/g, '    ').length;
export const unquoted = text => /^"[\s\S]*"$/.test(text.trim()) ? text.trim().slice(1, -1) : text.trim();
