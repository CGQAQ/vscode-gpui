// Breakpoints belong to files. Every thread of the program gets them, for the
// scripts that it has and for those that it loads later.
import { Sources } from './sources.mjs';

let last = 0;

const HITS = /^\s*(>=|>|<=|<|={1,3}|%)?\s*(\d+)\s*$/;

/** Whether a breakpoint counts after so many visits. */
function hitsOf(text) {
  const [, sign = '==', digits] = HITS.exec(text) ?? [];
  if (!digits) throw new Error(`Invalid hit condition "${text}". Expected an expression like "> 42" or "== 2".`);
  const wanted = Number(digits);
  switch (sign) {
    case '>': return n => n > wanted;
    case '>=': return n => n >= wanted;
    case '<': return n => n < wanted;
    case '<=': return n => n <= wanted;
    case '%': return n => wanted > 0 && n % wanted === 0;
    default: return n => n === wanted;
  }
}

/** The code for a message such as `Count {count}`. */
export function logCode(message) {
  let text = '', expression = '', depth = 0;
  const values = [];
  for (let i = 0; i < message.length; i++) {
    const c = message[i];
    if (c === '\\' && !depth && /[{}]/.test(message[i + 1] ?? '')) text += message[++i];
    else if (c === '{' && ++depth === 1) expression = '';
    else if (c === '}' && depth && --depth === 0) {
      values.push(`(() => { try { return (${expression}) } catch (e) { return e } })()`);
      text += '%s';
    } else if (depth) expression += c;
    else text += c === '%' ? '%%' : c;
  }
  if (depth) text += '{' + expression;
  return `console.log(${[JSON.stringify(text), ...values].join(', ')})`;
}

// The name of such code, so that nobody takes it for a part of the program.
export const OWN = 'code-gpui-breakpoint:';

function conditionOf({ condition, log, hits, stops }) {
  const asked = condition && `(() => { try { return (${condition}\n) } catch (e) { console.error('Breakpoint condition error: ' + (e && e.message || e)); return ${Boolean(stops)} } })()`;
  // A visit counts only if the condition is true, and the debugger counts.
  const code = !log || hits ? asked : `${asked ? asked + ' && ' : ''}(${logCode(log)}, false)`;
  return code && `${code}\n//# sourceURL=${OWN}${++last}`;
}

export class Breakpoints {
  /** Threads where only some breakpoints count, with the numbers of those. */
  #quiet = new Map();

  /** `targets()` are the threads, and `changed` tells the window about a breakpoint. */
  constructor(sources, targets, changed) {
    Object.assign(this, { sources, targets, changed });
    this.files = new Map();
  }

  async set(asked, rows) {
    const source = this.sources.find(asked);
    if (!source) return rows.map(() => ({ verified: false, message: 'This source is not a part of the program any more.' }));
    const key = source.key ?? 'ref:' + source.ref;
    const old = this.files.get(key)?.points ?? [];
    const points = rows.map(row => {
      const same = JSON.stringify(row);
      const at = old.findIndex(point => point?.same === same);
      return at < 0 ? this.#make(source, row, same) : old.splice(at, 1, undefined)[0];
    });
    this.files.set(key, { source, points });
    await Promise.all(old.filter(Boolean).map(point => this.#remove(point)));
    const fresh = points.filter(point => !point.told);
    await Promise.all(this.targets().flatMap(target => fresh.map(point => this.#place(target, point))));
    for (const point of fresh) point.told = true;
    return points.map(point => this.describe(point));
  }

  #make(source, row, same) {
    const point = { id: ++last, source, same, line: row.line - 1, column: row.column ? row.column - 1 : undefined, places: new Map(), visits: 0, log: row.logMessage };
    try {
      if (row.hitCondition) point.hits = hitsOf(row.hitCondition);
      if (point.log) point.logCode = logCode(row.logMessage);
      point.condition = conditionOf({ condition: row.condition?.trim(), log: row.logMessage, hits: point.hits, stops: this.stops });
    } catch (error) {
      point.problem = error.message;
    }
    return point;
  }

  describe({ id, line, column, at, problem }) {
    if (!at) return { id, verified: false, line: line + 1, ...column !== undefined && { column: column + 1 }, message: problem ?? 'Unbound breakpoint', ...!problem && { reason: 'pending' } };
    return { id, verified: true, line: at.line + 1, column: at.column + 1 };
  }

  /** Give a thread that has just come all breakpoints. */
  async start(target) {
    await Promise.all([...this.files.values()].flatMap(({ points }) => points.map(point => this.#place(target, point))));
  }

  /** Lets only some breakpoints stop a thread. Without numbers, all do so again. */
  async only(target, ids) {
    const points = [...this.files.values()].flatMap(({ points }) => points);
    if (ids) {
      this.#quiet.set(target, ids);
      await Promise.all(points.filter(({ id }) => !ids.has(id)).map(point => this.#remove(point, target)));
    } else if (this.#quiet.delete(target)) {
      await Promise.all(points.filter(point => !point.places.get(target)?.size).map(point => this.#place(target, point)));
    }
  }

  #counts(target, { id, problem }) { return !problem && (this.#quiet.get(target)?.has(id) ?? true); }

  /** A thread has ended, and takes its scripts along. */
  drop(target) {
    this.#quiet.delete(target);
    for (const { points } of this.files.values()) for (const point of points) point.places.delete(target);
  }

  /** A page has another document now. The places in the scripts of the old one are gone. */
  cleared(target, scripts) {
    for (const { points } of this.files.values()) {
      for (const { places } of points) {
        const ids = places.get(target);
        for (const [id, { at }] of ids ?? []) {
          if (!scripts.has(at?.scriptId)) continue;
          ids.delete(id);
          void target.channel.tell('Debugger.removeBreakpoint', { breakpointId: id });
        }
      }
    }
  }

  #ids(target, point) {
    if (!point.places.has(target)) point.places.set(target, new Map());
    return point.places.get(target);
  }

  async #place(target, point) {
    if (!this.#counts(target, point)) return;
    const { source, condition } = point, jobs = [];
    const where = source.path ? { urlRegex: this.sources.addresses(source.path) } : source.url && !source.made && { url: source.url };
    if (where) {
      jobs.push(target.channel.call('Debugger.setBreakpointByUrl', { ...where, lineNumber: point.line, columnNumber: point.column, condition })
        .then(({ breakpointId, locations }) => {
          this.#ids(target, point).set(breakpointId, { direct: true });
          return Promise.all(locations.map(place => this.#bound(target, point, place, true)));
        }));
    }
    if (source.path && !target.page && !/\.[cm]?js$/i.test(source.path)) jobs.push(this.#early(target, source));
    for (const script of target.scripts.values()) if (script.map?.sources) jobs.push(this.#inMap(target, script, point));
    // The same place can have a breakpoint already, which then stops there.
    await Promise.allSettled(jobs);
  }

  /** Some tools compile a file in memory. It stops at its start, so that its map can be read. */
  async #early(target, { path, key }) {
    if (target.early.has(key)) return;
    target.early.set(key, undefined);
    const { breakpointId } = await target.channel.call('Debugger.setBreakpointByUrl', { urlRegex: '(?:)' + this.sources.addresses(path), lineNumber: 0, columnNumber: 0 });
    target.early.set(key, breakpointId);
  }

  /** A program is about to compile a file. The breakpoints wait for it. */
  async announced(target, path, mapUrl) {
    mapUrl ??= /\/\/[#@]\s*sourceMappingURL=(\S+)\s*$/.exec(this.sources.read(path))?.[1];
    const map = mapUrl && await this.sources.load({ path, mapUrl, url: path });
    if (!map?.sources) return;
    const urlRegex = this.sources.addresses(path), file = { map };
    await Promise.all([...this.files.values()].flatMap(({ source, points }) => {
      const index = this.#index(file, source);
      if (index < 0) return [];
      return points.filter(point => this.#counts(target, point)).flatMap(point => map.generated(index, point.line, point.column).map(async ({ line, column }) => {
        const { breakpointId } = await target.channel.call('Debugger.setBreakpointByUrl', { urlRegex, lineNumber: line, columnNumber: column, condition: point.condition });
        this.#ids(target, point).set(breakpointId, {});
      }));
    }).map(job => job.catch(() => {})));
  }

  async #inMap(target, script, point) {
    const index = this.#index(script, point.source);
    if (index < 0 || !this.#counts(target, point)) return;
    await Promise.allSettled(script.map.generated(index, point.line, point.column).map(async ({ line, column }) => {
      const { breakpointId, actualLocation } = await target.channel.call('Debugger.setBreakpoint', {
        location: { scriptId: script.id, lineNumber: line, columnNumber: column }, condition: point.condition });
      this.#ids(target, point).set(breakpointId, { at: actualLocation });
      await this.#bound(target, point, actualLocation, false);
    }));
  }

  #index(script, source) {
    const { map } = script;
    map.keys ??= map.sources.map((_, i) => this.sources.ofMap(map, i).key);
    return source.key === undefined ? -1 : map.keys.indexOf(source.key);
  }

  /** A script with a map has come, and doesn't run yet. */
  async loaded(target, script) {
    const own = script.path && Sources.key(script.path);
    for (const { source, points } of this.files.values()) {
      if (this.#index(script, source) < 0) continue;
      await Promise.all(points.map(async point => {
        // Some tools compile a file in place. Then its lines are not those of the script.
        if (source.key === own) await this.#remove(point, target, true);
        await this.#inMap(target, script, point);
      }));
    }
  }

  async #bound(target, point, location, direct) {
    const place = direct ? { line: location.lineNumber, column: location.columnNumber ?? 0 } : await target.locate(location);
    if (!place || (point.at?.line === place.line && point.at.column === place.column)) return;
    // With more than one place, the first one is shown.
    if (point.at && point.at.line === point.line && place.line !== point.line) return;
    point.at = { line: place.line, column: place.column };
    if (point.told) this.changed(this.describe(point));
  }

  /** V8 has found the place of a breakpoint. */
  resolved(target, id, location) {
    for (const { points } of this.files.values()) {
      for (const point of points) {
        const known = point.places.get(target)?.get(id);
        if (known) void this.#bound(target, point, location, known.direct);
      }
    }
  }

  async #remove(point, only, direct) {
    await Promise.all([...point.places].filter(([target]) => !only || target === only).flatMap(([target, ids]) =>
      [...ids].filter(([, place]) => !direct || place.direct).map(([id]) => {
        ids.delete(id);
        return target.channel.tell('Debugger.removeBreakpoint', { breakpointId: id });
      })));
  }

  /** The breakpoints at a place where a thread stands already. */
  at(target, { scriptId, lineNumber, columnNumber }) {
    const here = ({ at }) => at?.scriptId === scriptId && at.lineNumber === lineNumber && at.columnNumber === columnNumber;
    return [...this.files.values()].flatMap(({ points }) => points.filter(point => [...point.places.get(target)?.values() ?? []].some(here)));
  }

  /** The breakpoints with these numbers of a thread. */
  hit(target, ids) {
    return [...this.files.values()].flatMap(({ points }) => points.filter(point => ids.some(id => point.places.get(target)?.has(id))));
  }
}
