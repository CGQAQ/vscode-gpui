import { basename, isAbsolute } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';

// The debug adapter owns sourceReference values. Retain the source object
// (including adapterData) here and expose only picker handles to the UI.
export function loadedSources({ session, docs, send, request, load, sourceInfo }) {
  let supported = false, pending;
  let entries = new Map();
  const available = () => supported || entries.size > 0;
  const notice = (text, level = 'info') => send({ type: 'message', level, text });

  function entry(source) {
    const ref = source?.sourceReference;
    if (ref != null && ref !== 0) {
      if (!Number.isSafeInteger(ref) || ref < 1) return;
      const info = sourceInfo(source, session.id);
      return { ...info, key: ref, detail: [info.uri.path, 'Reference ' + ref].filter(Boolean).join(' · ') };
    }
    const path = source?.path;
    const uri = typeof path === 'string' ? isAbsolute(path) && URI.file(path)
      : path?.scheme === 'file' && URI.revive(path);
    // Never interpret a relative or remote path against the host process cwd.
    if (!uri || uri.authority || !isAbsolute(uri.fsPath) || uri.fsPath.includes('\0')) return;
    const title = typeof source.name === 'string' ? source.name.trim() : '';
    return { key: uri.toString(), source, uri, title: title || basename(uri.fsPath), detail: uri.fsPath };
  }

  function cancel() {
    pending?.source.dispose(true);
    pending = undefined;
  }

  function capability(value) {
    if (supported === value) return;
    supported = value;
    if (!supported) {
      cancel();
      entries.clear();
    }
    session.publish({ kind: 'sourceSupport' });
  }

  async function changed({ reason, source }) {
    if (!['new', 'changed', 'removed'].includes(reason)) return;
    const info = entry(source);
    if (!info) return;
    const { key, uri } = info;
    const prior = entries.get(key);
    const before = available();
    if (reason === 'removed') entries.delete(key);
    else entries.set(key, info);
    if (available() !== before) session.publish({ kind: 'sourceSupport' });
    // Events racing a snapshot take precedence over the older response.
    if (pending?.events) pending.events.set(key, entries.get(key));
    else if (pending && (pending.selected === key || (!pending.selected && prior))) cancel();
    if (uri.scheme !== 'debug') return;
    const frame = reason === 'new' ? undefined : session.replaceFrameSource(key, entries.get(key));
    // An unload may contain only a reference. Its prior stack entry and
    // loadedSources entry can carry different optional paths.
    const generated = session.generated.updated(session, key, entries.get(key));
    const aliases = new Set([prior, frame, generated, info].filter(Boolean).map(item => item.uri.toString()));
    const current = uri.toString();
    if (reason !== 'removed') aliases.delete(current);
    for (const previous of aliases) {
      session.publish({ kind: 'sourceRemoved', uri: previous, session: session.id });
      await docs.virtual.endDebugSession(session.id, previous);
    }
    const doc = docs.virtual.get(current);
    if (reason !== 'changed' || !doc?.debug || doc.expired || entries.get(key) !== info) return;
    try {
      const result = await load(session, info);
      if (!session.stopping && entries.get(key) === info && docs.virtual.get(current) === doc) {
        await docs.virtual.refreshDebugSource(uri, result.text);
      }
    } catch (error) {
      if (!session.stopping && entries.get(key) === info) notice('Could not refresh ' + info.title + ': ' + error.message, 'warn');
    }
  }

  async function pick() {
    if (!available()) return notice(session.label + ' does not report loaded sources.');
    cancel();
    const job = pending = { source: new CancellationTokenSource(), events: new Map() };
    const token = job.source.token;
    const current = () => pending === job && !token.isCancellationRequested && session.focused() && !session.stopping;
    try {
      if (supported) {
        const { sources } = await session.request('loadedSources', {}, 10000);
        if (!current()) return;
        if (!Array.isArray(sources)) throw new Error('Invalid loadedSources response');
        const snapshot = new Map();
        const queue = [...sources];
        for (const source of queue) {
          if (Array.isArray(source?.sources)) for (const child of source.sources) queue.push(child);
          const item = entry(source);
          if (item) snapshot.set(item.key, item);
        }
        for (const [key, item] of job.events) {
          if (item) snapshot.set(key, item);
          else snapshot.delete(key);
        }
        entries = snapshot;
      }
      job.events = undefined;
      const options = [...entries.values()].sort((a, b) => a.title.localeCompare(b.title));
      if (!options.length) return notice('No loaded sources available for ' + session.label + '.');
      const reply = await request({
        type: 'pick', title: 'Loaded Sources', placeholder: 'Open a loaded source from ' + session.label,
        items: options.map(({ title, source, detail }, handle) => ({
          label: title, handle, description: [source.origin, detail].filter(Boolean).join(' · '),
        })),
      }, token);
      if (!current() || !reply.ok || !Number.isInteger(reply.value)) return;
      const selected = options[reply.value];
      if (!selected || entries.get(selected.key) !== selected) return;
      job.selected = selected.key;
      if (selected.uri.scheme === 'file') {
        await docs.open(selected.uri, true, { pinned: true });
      } else {
        const document = await load(session, selected);
        if (!current()) return;
        session.generated.remember(session, selected);
        await docs.virtual.showDebugSource({ ...document, uri: selected.uri, current });
      }
    } catch (error) {
      if (current()) notice('Could not open loaded sources for ' + session.label + ': ' + error.message, 'warn');
    } finally {
      if (pending === job) pending = undefined;
      job.source.dispose();
    }
  }

  function forUri(uri) {
    const item = entries.get(Number(new URLSearchParams(uri.query).get('ref')));
    return item?.uri.toString() === uri.toString() ? item : undefined;
  }

  return { available, cancel, capability, changed, pick, forUri };
}
