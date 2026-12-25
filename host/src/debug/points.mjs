// Breakpoints as the window asks for them: which ones wait for another one,
// whether any are active, and where on a line a debugger can stop.
import { randomUUID } from 'node:crypto';
import { basename } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { isHit } from './hits.mjs';

/** What the extension host knows of a breakpoint. */
export function plain({ path, generated, ...dto }) {
  if (dto.type === 'source') delete dto.owner;
  return dto;
}

/** The window counts lines and columns from 1. A breakpoint in the first column has the whole line. */
export function sourcePoint({ id, path, line, column, enabled = true, condition, hitCondition, logMessage, mode, triggeredBy },
  uri = URI.file(path)) {
  return {
    id: id || randomUUID(), type: 'source', uri, line: line - 1, character: column > 1 ? column - 1 : 0,
    enabled, condition, hitCondition, logMessage, mode, triggeredBy,
  };
}

export function windowPoints({ breakpoints, contributions, debuggers = [], menus, active, change, sync, changedSource, group, resend, notify, publish }) {
  // The waiting breakpoints of each session that it can stop at by now.
  const reached = new WeakMap();
  let activated = true, known;
  // Files whose breakpoints have moved with the text. Programs hear of it when the file is saved.
  const moved = new Set();

  const waits = (session, bp) => !!bp.triggeredBy && !reached.get(session)?.has(bp.id);

  /** Set the breakpoints that waited for the one that was just hit. */
  async function hit(session, ids, frame) {
    const all = [...breakpoints.values()];
    const waiting = all.filter(bp => bp.enabled && waits(session, bp));
    if (!waiting.length) return;
    const triggers = new Set(all
      .filter(bp => bp.type === 'source' && isHit(bp, session.results.get(bp.id), ids, frame)).map(bp => bp.id));
    const groups = new Set();
    for (const bp of waiting) {
      if (!triggers.has(bp.triggeredBy)) continue;
      if (!reached.has(session)) reached.set(session, new Set());
      reached.get(session).add(bp.id);
      groups.add(group(bp));
    }
    await Promise.all([...groups].map(path => sync(session, path)));
  }

  function setActivated(value) {
    if (value === activated) return false;
    activated = value;
    return true;
  }

  async function apply({ added = [], changed = [], removed = [], enable = [], disable = [], activated: wake }) {
    const rows = [];
    for (const row of changed) {
      const bp = breakpoints.get(row.id);
      if (bp?.path) rows.push({ ...plain(bp), ...sourcePoint(row) });
    }
    for (const [ids, enabled] of [[enable, true], [disable, false]]) {
      for (const id of ids) {
        const bp = breakpoints.get(id);
        if (bp && bp.enabled !== enabled) rows.push({ ...plain(bp), enabled });
      }
    }
    const all = typeof wake === 'boolean' && setActivated(wake);
    await change(added.filter(row => typeof row.path === 'string').map(row => sourcePoint(row)),
      removed.filter(id => breakpoints.has(id)), rows);
    if (all) await resend();
  }

  /** Breakpoints have moved with the text of a file. */
  async function move({ path, points, later }) {
    const rows = points.filter(row => breakpoints.get(row.id)?.path === path)
      .map(row => ({ ...plain(breakpoints.get(row.id)), ...sourcePoint({ ...row, path }) }));
    if (later) moved.add(path);
    await change([], [], rows, later);
  }

  /** The file has the text that the breakpoints belong to. */
  function saved(path) {
    return moved.delete(path) ? changedSource(path) : undefined;
  }

  /** The window has all breakpoints of files. Keep what extensions know about the ones that stay. */
  function restore(points) {
    const files = new Set();
    for (const bp of breakpoints.values()) if (bp.type === 'source' && !bp.generated) files.add(bp.id);
    const added = [], changed = [];
    for (const row of points) {
      const known = files.delete(row.id);
      (known ? changed : added).push(known ? { ...plain(breakpoints.get(row.id)), ...sourcePoint(row) } : sourcePoint(row));
    }
    return change(added, [...files], changed);
  }

  /** The places on a line where the debugger can stop, for the marks between the text. */
  async function locations({ path, lines }) {
    const session = active();
    if (!session || typeof path !== 'string') return;
    // The window asks once for each line, maybe just before an adapter is ready.
    await session.settled;
    if (session !== active() || !session.supportsLocations) return;
    const source = session.localSource(path) ?? { name: basename(path), path: URI.file(path) };
    await Promise.all(lines.map(async line => {
      // An adapter that fails here has nothing to show. The breakpoints still work.
      const result = await session.request('breakpointLocations', { source, line }).catch(() => undefined);
      if (session !== active() || session.stopping) return;
      const places = (result?.breakpoints ?? []).filter(place => place.line === line).map(place => place.column || 1);
      const columns = [...new Set(places)].sort((a, b) => a - b);
      publish({ kind: 'locations', session: session.id, path, line, columns });
    }));
  }

  /**
   * The languages whose files can have breakpoints, and those that a debugger can run. There are none of the
   * second kind without a debugger that is on. A condition can change with the context.
   */
  function refreshLanguages() {
    const languages = [...new Set(contributions
      .filter(entry => typeof entry?.language === 'string' && menus.taskEnabled(entry.when))
      .map(entry => entry.language))];
    const on = debuggers.filter(entry => typeof entry?.type === 'string' && entry.type !== '*' && menus.taskEnabled(entry.when));
    const runs = [...new Set(on.flatMap(entry => entry.languages ?? []))].filter(language => typeof language === 'string');
    const next = { kind: 'languages', languages, debuggers: on.length ? runs : undefined };
    if (JSON.stringify(next) === JSON.stringify(known)) return;
    known = next;
    publish(next);
  }

  /** What a debugger always says about breakpoints that it could not set. The window shows it without its links. */
  function unverified(type) {
    const entry = debuggers.find(entry => entry?.type === type && typeof entry.strings?.unverifiedBreakpoints === 'string');
    const languages = (entry?.languages ?? []).filter(language => typeof language === 'string');
    const text = entry?.strings.unverifiedBreakpoints.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').trim().slice(0, 1024);
    return text && languages.length ? { languages, text } : undefined;
  }

  return {
    apply, restore, move, saved, locations, refreshLanguages, unverified, waits, hit,
    get activated() { return activated; },
    async activate(value) {
      setActivated(value);
      notify();
      await resend();
    },
    /** An extension that adds a breakpoint wants it to work. */
    wake: () => setActivated(true),
    /** A removed breakpoint can no longer be waited for. */
    unlink(removed, changed) {
      const kept = new Set([...removed, ...changed.map(bp => bp.id)]);
      return [...breakpoints.values()]
        .filter(bp => bp.triggeredBy && removed.includes(bp.triggeredBy) && !kept.has(bp.id))
        .map(bp => ({ ...plain(bp), triggeredBy: undefined }));
    },
    /** A breakpoint that waits for another one than before starts over. */
    rearm(session, ids) {
      for (const id of ids) reached.get(session)?.delete(id);
    },
  };
}
