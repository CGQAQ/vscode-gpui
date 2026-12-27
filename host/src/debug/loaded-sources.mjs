import { isAbsolute, posix } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { placeOf } from './script-place.mjs';

// The debug adapter owns sourceReference values. Retain the source object
// (including adapterData) here and expose only picker handles to the UI.
export function loadedSources({ session, docs, send, request, load, sourceInfo, folders }) {
  let supported = false, isListed = false, hasAnswer = false, pending;
  let entries = new Map();
  // The changes since each question for the whole list. They are newer than its answer.
  const news = new Set();
  const available = () => supported || entries.size > 0;
  /** Whether the list is complete, or has all that there will be. */
  const isReady = () => supported ? hasAnswer : entries.size > 0;
  const notice = (text, level = 'info') => send({ type: 'message', level, text });

  function entry(source) {
    const ref = source?.sourceReference;
    if (ref != null && ref !== 0) {
      if (!Number.isSafeInteger(ref) || ref < 1) return;
      const info = sourceInfo(source, session.id);
      return { ...info, key: ref, detail: [info.uri.path, 'Reference ' + ref].filter(Boolean).join(' · ') };
    }
    const path = source?.path, { computer } = session;
    // Never interpret a relative or remote path against the host process cwd.
    const uri = typeof path === 'string' ? !computer.far && isAbsolute(path) && URI.file(path) : path && URI.revive(path);
    if (!uri) return;
    const isThere = (computer.far || computer.provided) && computer.has(uri);
    if (!isThere && (uri.scheme !== 'file' || uri.authority || !isAbsolute(uri.fsPath))) return;
    const detail = isThere ? computer.path(uri) : uri.fsPath;
    if (detail.includes('\0')) return;
    const title = typeof source.name === 'string' ? source.name.trim() : '';
    return { key: uri.toString(), source, uri, title: title || posix.basename(uri.path), detail };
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
      isListed = hasAnswer = false;
    }
    session.publish({ kind: 'sourceSupport' });
  }

  async function fetch() {
    const changes = new Map();
    news.add(changes);
    try {
      const { sources } = await session.request('loadedSources', {}, 10000);
      if (!Array.isArray(sources)) throw new Error('Invalid loadedSources response');
      const snapshot = new Map();
      const queue = [...sources];
      for (const source of queue) {
        if (Array.isArray(source?.sources)) for (const child of source.sources) queue.push(child);
        const item = entry(source);
        if (item) snapshot.set(item.key, item);
      }
      for (const [key, item] of changes) {
        if (item) snapshot.set(key, item);
        else snapshot.delete(key);
      }
      return snapshot;
    } finally {
      news.delete(changes);
    }
  }

  /** Ask for the whole list once. The events of the debugger keep it up to date. */
  async function list() {
    if (!supported || isListed || session.stopping) return;
    isListed = true;
    try {
      const snapshot = await fetch();
      if (!supported || session.stopping) return;
      entries = snapshot;
    } catch (error) {
      isListed = false;
      if (!session.stopping) session.publish({ kind: 'output', text: 'Could not list the loaded scripts: ' + error.message });
    }
    hasAnswer = true;
    session.publish({ kind: 'sources' });
  }

  function rows() {
    return [...entries].map(([key, { source, uri, title, detail }]) => {
      const path = uri.scheme !== 'debug' ? detail : typeof source.path === 'string' && source.path ? source.path : title;
      return { id: String(key), path: detail, ...placeOf(path, folders(), session.computer) };
    });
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
    session.publish({ kind: 'sources' });
    for (const changes of news) changes.set(key, entries.get(key));
    if (pending && !pending.isListing && (pending.selected === key || (!pending.selected && prior))) cancel();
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

  async function show(info, current, options) {
    if (info.uri.scheme !== 'debug') return docs.open(info.uri, true, options);
    const document = await load(session, info);
    if (!current()) return;
    session.generated.remember(session, info);
    await docs.virtual.showDebugSource({ ...document, uri: info.uri, current, preserveFocus: options.preserveFocus });
  }

  /** Open a row of the list. A program in the background keeps its own scripts. */
  async function open(id, options) {
    const info = [...entries.values()].find(({ key }) => String(key) === id);
    if (!info) return;
    cancel();
    const job = pending = { source: new CancellationTokenSource(), selected: info.key };
    const current = () => pending === job && !job.source.token.isCancellationRequested && !session.stopping;
    try {
      await show(info, current, options);
    } catch (error) {
      if (current()) notice('Could not open ' + info.title + ': ' + error.message, 'warn');
    } finally {
      if (pending === job) pending = undefined;
      job.source.dispose();
    }
  }

  async function pick() {
    if (!available()) return notice(session.label + ' does not report loaded sources.');
    cancel();
    const job = pending = { source: new CancellationTokenSource(), isListing: true };
    const token = job.source.token;
    const current = () => pending === job && !token.isCancellationRequested && session.focused() && !session.stopping;
    try {
      if (supported) {
        const snapshot = await fetch();
        if (!current()) return;
        entries = snapshot;
        isListed = hasAnswer = true;
        session.publish({ kind: 'sources' });
      }
      job.isListing = false;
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
      await show(selected, current, { pinned: true });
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

  return { available, isReady, cancel, capability, changed, pick, forUri, list, rows, open };
}
