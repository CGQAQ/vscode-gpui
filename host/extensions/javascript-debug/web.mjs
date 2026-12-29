// Pages have addresses, and editors have files. This says which file a server
// has sent for an address, and which addresses a file can have.
import { statSync } from 'node:fs';
import { isAbsolute, join, relative, resolve, sep } from 'node:path';
import { expression, slashes } from './glob.mjs';

const isFile = path => { try { return statSync(path).isFile(); } catch { return false; } };
export const isAddress = text => /^[a-z][\w+.-]+:\/\//i.test(text) && !/^file:/i.test(text);

/** Pages of the browser itself and of its extensions. */
export const INNER = '(?:chrome|chrome-extension|chrome-untrusted|chrome-search|devtools|edge|extension)://';
export const isInner = address => new RegExp('^' + INNER).test(address);

const HOST = 'https?:\\/\\/[^/?#]+';
const plain = text => text.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&');

/** Where the pages of extensions have the files of this computer, as in `webview-uri.mjs`. */
const FILES = 'https://vscode-resource.local';

/** A character as it is in an address, and as it can be written there. */
const coded = (c, letters) => {
  if (/[\w.~/-]/.test(c)) return letters(c);
  const hidden = [...Buffer.from(c)].map(byte => '%' + byte.toString(16).toUpperCase().padStart(2, '0')).join('');
  return `(?:${plain(encodeURI(c))}|${hidden.replace(/[A-F]/g, digit => `[${digit}${digit.toLowerCase()}]`)})`;
};

/** The pages of extensions. An address there has the whole path of its file. */
export class Files {
  pathOf(address) {
    const url = URL.parse(address);
    if (url?.origin !== FILES) return;
    let path;
    try { path = decodeURIComponent(url.pathname); } catch { return; }
    return [resolve(path.replace(/^\/(?=[a-z]:)/i, ''))].find(isFile);
  }

  addresses(path, letters) {
    return [plain(FILES + '/') + [...slashes(path).replace(/^\//, '')].map(c => coded(c, letters)).join('')];
  }

  patterns(glob, letter) {
    return isAddress(glob) || glob.startsWith('**') ? [] : [plain(FILES + '/') + expression(glob.replace(/^\//, ''), c => coded(c, letter))];
  }
}

export class Web {
  /** `pathMapping` has the start of an address and its folder. The rest is in `webRoot`. */
  constructor({ webRoot, pathMapping = {}, url }) {
    const rows = Object.entries({ ...webRoot && { '/': webRoot }, ...pathMapping }).filter(([, folder]) => typeof folder === 'string' && folder);
    this.rows = rows.map(([start, folder]) => {
      const [, origin = '', path] = /^([a-z][\w+.-]*:\/\/[^/]+)?(.*)$/i.exec(start);
      return { origin, start: '/' + path.replace(/^\/|\/$/g, ''), folder: resolve(folder) };
    }).sort((a, b) => Boolean(b.origin) - Boolean(a.origin) || b.start.length - a.start.length);
    // Other sites have files with the same names, such as those with libraries.
    this.origin = /^https?:/i.test(url ?? '') ? URL.parse(url)?.origin : undefined;
  }

  /** The file that a server has sent, if it is there. */
  pathOf(address) {
    const url = URL.parse(address);
    if (!url || !/^https?:$/.test(url.protocol)) return;
    let path = url.pathname;
    try { path = decodeURIComponent(path); } catch { /* The name has a percent sign. */ }
    // Vite has this for files outside of its folder.
    const [, outside] = /^\/@fs(\/.*)$/.exec(path) ?? [];
    if (outside) return [resolve(outside.replace(/^\/(?=[a-z]:)/i, ''))].find(isFile);
    for (const { origin, start, folder } of this.rows) {
      if (origin ? origin.toLowerCase() !== url.origin : this.origin && this.origin !== url.origin) continue;
      const inside = start === '/' ? path : path === start || path.startsWith(start + '/') ? path.slice(start.length) : undefined;
      if (inside === undefined) continue;
      const whole = join(folder, inside);
      if (whole !== folder && !whole.startsWith(folder.endsWith(sep) ? folder : folder + sep)) continue;
      // Servers leave out the end of the name of a page.
      const found = [...inside.endsWith('/') ? [] : [whole], join(whole, 'index.html'), ...inside.endsWith('/') ? [] : [whole + '.html']].find(isFile);
      if (found) return found;
    }
  }

  /** The addresses of a file, as the sources of regular expressions. */
  addresses(path, letters) {
    const texts = this.#starts(path).map(({ start, rest }) => {
      const [, name] = /^(.*?)(?:(?:^|\/)index)?\.html?$/i.exec(rest) ?? [];
      if (name === undefined) return start + letters(encodeURI(rest));
      return `${start}(?:${letters(encodeURI(rest))}|${letters(encodeURI(name))}\\/?)`;
    });
    return [...texts, `${HOST}\\/@fs\\/${letters(encodeURI(slashes(path).replace(/^\//, '')))}`];
  }

  #starts(path) {
    return this.rows.flatMap(({ origin, start, folder }) => {
      const way = relative(folder, path);
      if (way.startsWith('..') || isAbsolute(way)) return [];
      const site = origin ? plain(origin) : this.origin ? plain(this.origin) : HOST;
      return [{ start: site + plain(start === '/' ? '/' : start + '/'), rest: slashes(way) }];
    });
  }

  /** The addresses that a pattern for files means. */
  patterns(glob, letter) {
    return this.rows.flatMap(({ origin, start, folder }) => {
      const root = slashes(folder) + '/';
      if (!glob.toLowerCase().startsWith(root.toLowerCase())) return [];
      return [(origin ? plain(origin) : HOST) + plain(start === '/' ? '/' : start + '/') + expression(glob.slice(root.length), letter)];
    });
  }
}
