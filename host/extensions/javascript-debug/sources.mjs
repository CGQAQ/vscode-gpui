// The files that a program comes from: those that run, and those that they were
// made of. Some are on no disk, such as the inner parts of Node.js.
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, normalize, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { expression, matcher, slashes } from './glob.mjs';
import { SourceMap } from './source-map.mjs';

const WINDOWS = process.platform === 'win32';
// Two names that only differ in the size of letters are one file there.
const CASELESS = process.platform !== 'linux';
const INTERNALS = '<node_internals>';

const letter = c => {
  const plain = c.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&');
  return CASELESS && /[a-z]/i.test(c) ? `[${c.toLowerCase()}${c.toUpperCase()}]` : plain;
};
const anyCase = text => [...text].map(letter).join('');

export class Sources {
  #byKey = new Map(); #byRef = new Map(); #there = new Map();

  /** `config` is the configuration of the debugger, with whole paths. */
  constructor(config, workspace) {
    /** Files that somebody chose to skip or to see, whatever the configuration says. */
    this.toggled = new Map();
    this.workspace = workspace;
    this.localRoot = config.localRoot;
    this.remoteRoot = config.remoteRoot;
    this.overrides = Object.entries(config.sourceMapPathOverrides ?? {});
    const whole = glob => {
      const [, not, rest] = /^(!?)(.*)$/s.exec(slashes(glob));
      return not + (/^(\*\*|\/|[a-z]:|<)/i.test(rest) || !workspace ? rest : slashes(workspace) + '/' + rest.replace(/^\.\//, ''));
    };
    this.skip = (config.skipFiles ?? []).filter(glob => typeof glob === 'string').map(whole);
    this.skips = matcher(this.skip);
    this.useMaps = config.sourceMaps !== false;
    this.maps = matcher((config.resolveSourceMapLocations ?? ['**', '!**/node_modules/**']).map(whole));
  }

  static key(path) {
    const name = slashes(normalize(path));
    return CASELESS ? name.toLowerCase() : name;
  }

  #local(path) {
    if (this.remoteRoot && this.localRoot && slashes(path).startsWith(slashes(this.remoteRoot))) {
      return join(this.localRoot, slashes(path).slice(this.remoteRoot.length));
    }
    return path;
  }

  /** The file for the address of a script, if it is one. */
  pathOf(url) {
    let path;
    if (url.startsWith('file:')) {
      const { pathname, host } = new URL(url);
      // A program on another system has paths that this one can't read.
      const there = this.remoteRoot && !/^\/[a-z]:/i.test(pathname);
      try { path = there ? decodeURIComponent(pathname) : fileURLToPath(host ? url : url.replace(/[?#].*$/, '')); } catch { return; }
    } else if (isAbsolute(url) || /^[a-z]:[\\/]/i.test(url)) path = url;
    else return;
    path = this.#local(path);
    return WINDOWS ? normalize(path).replace(/^[A-Z]:/, drive => drive.toLowerCase()) : path;
  }

  #exists(path) {
    if (!this.#there.has(path)) this.#there.set(path, existsSync(path));
    return this.#there.get(path);
  }

  /** The addresses that a script from this file can have, as a regular expression. */
  addresses(path) {
    let there = path;
    if (this.remoteRoot && this.localRoot) {
      const way = relative(this.localRoot, path);
      if (!way.startsWith('..') && !isAbsolute(way)) there = this.remoteRoot.replace(/[\\/]$/, '') + '/' + slashes(way);
    }
    const url = path => /^\/(?!\/)/.test(path) && WINDOWS ? 'file://' + encodeURI(path) : pathToFileURL(path).href;
    const names = [url(there), there];
    try {
      // A link to a folder is a common thing, and Node goes to its end.
      const real = realpathSync.native(path);
      if (there === path && Sources.key(real) !== Sources.key(path)) names.push(url(real));
    } catch { /* It isn't on this computer. */ }
    return `^(?:${names.map(anyCase).join('|')})(?:\\?.*)?$`;
  }

  /** What V8 must pass over by itself: the scripts whose address fits. */
  get hiddenScripts() {
    const chosen = [...this.toggled].filter(([source]) => source.path).map(([source, skip]) => ({ not: !skip, text: this.addresses(source.path).slice(1, -1) }));
    if (!this.skip.length && !chosen.length) return [];
    const parts = [...this.skip.map(glob => {
      const not = glob.startsWith('!'), text = not ? glob.slice(1) : glob;
      if (text.startsWith(INTERNALS)) return { not, text: 'node:.*' };
      const start = text.startsWith('**') ? '' : text.startsWith('/') ? 'file:\\/\\/' : 'file:\\/\\/\\/';
      return { not, text: start + expression(text, c => anyCase(/[a-z:/]/i.test(c) ? c : encodeURI(c))) };
    }), ...chosen];
    // The last one that fits decides.
    return parts.flatMap(({ not, text }, i) => {
      const later = parts.slice(i + 1).filter(part => part.not).map(part => `(?!${part.text}$)`);
      return not ? [] : [`^${later.join('')}${text}$`];
    });
  }

  #keep(key, make) {
    let source = this.#byKey.get(key);
    if (!source) {
      source = make();
      if (!source.path || !this.#exists(source.path)) {
        source.ref = this.#byRef.size + 1;
        this.#byRef.set(source.ref, source);
      }
      this.#byKey.set(key, source);
    }
    return source;
  }

  /** The source for a script itself. */
  ofScript(script) {
    const { url, path, target, id } = script;
    if (path) return this.#keep(Sources.key(path), () => ({ path, name: basename(path), key: Sources.key(path), text: () => target.textOf(id) }));
    const name = url.startsWith('node:') ? `${INTERNALS}/${url.slice(5)}` : `<eval>/${url || 'VM' + id}`;
    return this.#keep(url.startsWith('node:') ? url : `${target.id}:${id}`, () => ({
      name: name.replace(/^.*\//, m => m === '<eval>/' ? '' : m).trim(), shown: name, url, script, inner: url.startsWith('node:'),
      text: () => target.textOf(id),
    }));
  }

  /** The source that a map names. */
  ofMap(map, index) {
    const { name, text } = map.sources[index];
    map.found ??= [];
    return map.found[index] ??= (() => {
      const path = this.#resolve(name, map.base);
      return this.#keep(Sources.key(path), () => ({ path, name: basename(path), key: Sources.key(path), text: async () => text }));
    })();
  }

  #resolve(name, base) {
    const root = this.workspace ?? dirname(base);
    for (const [pattern, place] of this.overrides) {
      const [head, tail] = pattern.split('*');
      if (tail === undefined ? name !== pattern : !name.startsWith(head) || !name.endsWith(tail)) continue;
      return this.#clean(place.replace('*', () => name.slice(head.length, name.length - tail.length)));
    }
    const [, packed] = /^(?:webpack|turbopack|rspack):\/\/[^/]*\/(.*?)(?:\?\w*)?$/.exec(name) ?? [];
    if (packed !== undefined) {
      if (/^([a-z]:)?\//i.test(packed) || /^[a-z]:/i.test(packed)) return this.#clean(packed);
      return this.#clean(resolve(root, packed.replace(/^\.\/~\//, 'node_modules/').replace(/^(\[project]|\(\w+\))\//, '')));
    }
    if (/^file:/.test(name)) return this.pathOf(name) ?? name;
    const path = resolve(dirname(base), name);
    let decoded = path;
    try { decoded = resolve(dirname(base), decodeURIComponent(name)); } catch { /* The name has a percent sign. */ }
    return this.#clean(!existsSync(path) && existsSync(decoded) ? decoded : path);
  }

  #clean(path) {
    const whole = this.#local(normalize(path));
    return WINDOWS ? whole.replace(/^[A-Z]:/, drive => drive.toLowerCase()) : whole;
  }

  /** The map of a script, if it has one and may use it. */
  async load(script) {
    const { mapUrl, path } = script;
    if (!mapUrl || !this.useMaps || !path || !this.maps(path)) return;
    try {
      let text, base = path;
      const [, coded, data] = /^data:[^,]*?(;base64)?,(.*)$/s.exec(mapUrl) ?? [];
      if (data !== undefined) text = coded ? Buffer.from(data, 'base64').toString() : decodeURIComponent(data);
      else if (/^https?:/.test(mapUrl)) return;
      else {
        base = /^file:/.test(mapUrl) ? this.pathOf(mapUrl) : resolve(dirname(path), decodeURI(mapUrl));
        text = readFileSync(base, 'utf8');
      }
      const map = new SourceMap(JSON.parse(text.replace(/^\)]}'[^\n]*\n/, '')));
      map.base = base;
      return map;
    } catch (error) {
      return { problem: `Could not read source map for ${script.url}: ${error.message}` };
    }
  }

  /** The text of a file, or none. */
  read(path) { try { return readFileSync(path, 'utf8'); } catch { return ''; } }

  byRef(ref) { return this.#byRef.get(ref); }

  /** The source that the window means. */
  find({ path, sourceReference }) {
    return sourceReference ? this.#byRef.get(sourceReference) : path ? { path, key: Sources.key(path) } : undefined;
  }

  isSkipped(source) {
    return this.toggled.get(source) ?? (this.skip.length > 0 && this.skips(source.path ?? source.shown));
  }

  /** Skip a file from now on, or show it again. */
  toggle(asked) {
    const source = asked && (this.#byKey.get(asked.key) ?? asked);
    if (!source) throw new Error('This source is not a part of the program.');
    this.toggled.set(source, !this.isSkipped(source));
  }

  /** What the window gets to know about a source. */
  describe(source) {
    const { path, name, shown, ref } = source;
    return { name: shown?.startsWith(INTERNALS) ? shown : name, path: path ?? shown, sourceReference: ref ?? 0,
      ...this.isSkipped(source) && { presentationHint: 'deemphasize', origin: 'Skipped by skipFiles' } };
  }
}
