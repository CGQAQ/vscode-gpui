// A positive DAP sourceReference is meaningful only within its adapter
// session. Keep the actual Source private, including path labels and
// adapterData, and key setBreakpoints by stable object identity.
import { isDeepStrictEqual } from 'node:util';
import { URI } from 'vs/base/common/uri.js';

export class GeneratedSource {
  constructor(owner, info) {
    this.owner = owner;
    this.info = info;
    this.uri = info.uri.toString();
    this.retired = false;
  }

  live(session) { return !this.retired && this.owner === session.id && !session.stopping; }
}

export function generatedSources({ sessions, docs, breakpoints, change, dispatch, sync, notifyPoints }) {
  const bySession = new WeakMap();

  function byReference(session) {
    let map = bySession.get(session);
    if (!map) bySession.set(session, map = new Map());
    return map;
  }

  function prior(session, uri) {
    const ref = Number(new URLSearchParams(uri.query).get('ref'));
    const group = bySession.get(session)?.get(ref);
    if (group?.live(session) && group.uri === uri.toString()) return group;
  }

  function retire(session, group) {
    group.retired = true;
    bySession.get(session).delete(group.info.source.sourceReference);
    session.syncing.delete(group);
    if (session.cursor.key === group) dispatch(session.cursor.clear());
    const ids = [];
    for (const bp of breakpoints.values()) if (bp.generated === group) ids.push(bp.id);
    if (ids.length) dispatch(change([], ids));
  }

  // A changed or replaced descriptor must invalidate a slow binding response.
  // A reference can be reused after unloading. Never carry over old locations.
  function remember(session, info, changed = false) {
    const ref = info?.source.sourceReference;
    if (!Number.isSafeInteger(ref) || ref < 1 || session.stopping) return;
    const entries = byReference(session);
    let group = entries.get(ref);
    if (group && group.uri !== info.uri.toString()) {
      retire(session, group);
      group = undefined;
    }
    if (!group) {
      entries.set(ref, group = new GeneratedSource(session.id, info));
    } else if (changed || !isDeepStrictEqual(group.info.source, info.source)) {
      group.info = info;
      const bound = [...breakpoints.values()].filter(bp => bp.generated === group);
      if (bound.length || session.cursor.key === group) {
        for (const bp of bound) session.results.delete(bp.id);
        notifyPoints();
        dispatch(sync(session, group));
      }
    }
    return group;
  }

  function updated(session, ref, next) {
    const group = bySession.get(session)?.get(ref);
    if (!group) return;
    const previous = group.info;
    if (!next || group.uri !== next.uri.toString()) retire(session, group);
    else remember(session, next, true);
    return previous;
  }

  function resolve(uri) {
    const session = sessions.get(new URLSearchParams(uri.query).get('session'));
    if (!session || session.stopping || session.dto.configuration.noDebug || uri.scheme !== 'debug') return;
    const current = prior(session, uri);
    if (current) return current;
    const info = session.sourceForUri(uri.toString()) ?? session.loaded.forUri(uri);
    if (info) return remember(session, info);
  }

  function resolveEditor(session, event) {
    if (!session || event.sessionId !== session.id || typeof event.uri !== 'string' || event.path != null ||
        !Number.isSafeInteger(event.line) || event.line <= 0) return;
    const doc = docs.virtual.get(event.uri);
    if (doc?.debug?.session !== session.id || doc.expired || !doc.displayed ||
        doc.version !== event.version || doc.model !== event.model) return;
    return resolve(doc.uri);
  }

  const resolvedLine = (bp, result) =>
    result?.verified && Number.isSafeInteger(result.line) && result.line > 0 ? result.line : bp.line + 1;

  async function action(session, event) {
    const bp = breakpoints.get(event.id);
    if (!session || session.id !== event.sessionId || !bp?.generated?.live(session)) return;
    if (event.action === 'removeGenerated') return change([], [bp.id]);
    const line = resolvedLine(bp, session.results.get(bp.id));
    await docs.virtual.show(URI.revive(bp.uri), { pinned: true, selection: {
      startLineNumber: line, startColumn: 1, endLineNumber: line, endColumn: 1,
    } });
  }

  return { remember, prior, updated, resolve, resolveEditor, resolvedLine, action };
}
