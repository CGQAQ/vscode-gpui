// Proposed APIs use half-open, one-based ranges, except for the older
// registerDiffInformationCommand API, where an empty side ends at zero.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { DefaultLinesDiffComputer } from 'vs/editor/common/diff/defaultLinesDiffComputer/defaultLinesDiffComputer.js';
import { fileUri, isAnyFile, keyOf, resourceOf } from './texts.mjs';

function legacy([a, b, c, d]) {
  return {
    originalStartLineNumber: a === b ? a - 1 : a, originalEndLineNumber: a === b ? 0 : b - 1,
    modifiedStartLineNumber: c === d ? c - 1 : c, modifiedEndLineNumber: c === d ? 0 : d - 1,
  };
}

const computer = new DefaultLinesDiffComputer();
function changes(before, after, ignoreTrimWhitespace = false) {
  // Automatic computation runs in the extension host. Keep it bounded and
  // decline partial results when the upstream diff algorithm times out.
  if (before.length + after.length > 2 * 1024 * 1024) return;
  // A file consisting mostly of newlines can create millions of line objects.
  for (const value of [before, after]) {
    let count = 1;
    for (const _ of value.matchAll(/\r\n?|\n/g)) if (++count > 100_000) return;
  }
  const result = computer.computeDiff(before.split(/\r\n?|\n/), after.split(/\r\n?|\n/),
    { maxComputationTimeMs: 100, ignoreTrimWhitespace, computeMoves: false });
  if (result.hitTimeout) return;
  return result.changes.map(({ original: a, modified: b }) =>
    [a.startLineNumber, a.endLineNumberExclusive, b.startLineNumber, b.endLineNumberExclusive]);
}

export function createDiffInformation({ ext, docs, diff, choices, watchEditors, dispatch, request, send, places }) {
  const observers = new Map();
  const jobs = new Map();
  const gutters = new Map();
  // The original that the native side already has for each of these files.
  const originals = new Map();
  // The buttons above the small comparison below a changed line. The window
  // compares files of a local repository itself, and they come first.
  const changeKeys = resource => ({ originalResource: resource, originalResourceScheme: resource ? URI.parse(resource).scheme : 'git' });
  const titles = places.add('scm/change/title', ({ path, resource, ranges, index }) =>
    ({ values: changeKeys(resource), args: [resourceOf(path), ranges.map(legacy), index] }));
  titles.fix([changeKeys()]);
  let generation = 0;

  // An editor can show a comparison alongside a normal view of the same
  // resource. Their original revisions and command results can differ.
  const jobKey = (uri, editor) => docs.comparisonOf(editor) ? '\0' + editor : uri.toString();
  const resource = doc => doc.uri ?? resourceOf(doc.path);
  const unsubscribe = docs.virtual.onChange(() => schedule());

  function snapshot(uri) {
    return docs.owns(uri)
      ? docs.editorDocument(keyOf(uri)) ?? docs.diffDocument(uri.fsPath)
      : docs.virtual.get(uri.toString());
  }

  function createReader(uri, doc, token, baseline) {
    if (!doc) return async () => [];
    const targets = choices(uri, doc.languageId);
    if (baseline) {
      const original = URI.parse(baseline);
      targets.unshift({ nativeDiff: true, provider: { resolve: () => original }, valid: () => true });
    }
    async function compare({ primary, nativeDiff, provider, valid }) {
      try {
        const original = URI.revive(await provider.resolve(uri, token));
        if (!original || !valid() || token.isCancellationRequested) return;
        const cached = nativeDiff && docs.virtual.get(original.toString());
        const before = cached?.text ?? await diff.source(original);
        if (!valid() || token.isCancellationRequested) return;
        const lines = changes(before, doc.text);
        if (lines) return { primary, nativeDiff, before, label: provider.label, info: { original, modified: uri, changes: lines, documentVersion: doc.version } };
      } catch {
        // A missing original or an unavailable provider doesn't invalidate
        // results from unrelated comparisons.
      }
    }
    // Hidden documents only need the primary comparison. Opening another
    // editor can request additional providers without reading that one again.
    const pending = new Map();
    return async (all = true) => {
      const entries = await Promise.all(targets.filter(t => all || t.primary).map(target => {
        if (!pending.has(target)) pending.set(target, compare(target));
        return pending.get(target);
      }));
      return entries.filter(Boolean);
    };
  }

  function stop(key) {
    const job = jobs.get(key);
    if (!job) return;
    jobs.delete(key);
    clearTimeout(job.timer);
    job.source.dispose(true);
  }

  function schedule(providersChanged = false) {
    if (!watchEditors && !observers.size && !gutters.size && !jobs.size) return;
    if (providersChanged) generation++;
    const requested = new Map();
    function request(uri, editor) {
      const key = jobKey(uri, editor);
      if (!requested.has(key)) requested.set(key, { uri, handles: [], editors: [] });
      return requested.get(key);
    }
    for (const [handle, uri] of observers) request(uri).handles.push(handle);
    if (watchEditors) for (const editor of docs.visibleEditors().keys()) {
      const doc = docs.editorDocument(editor);
      if (doc) request(resource(doc), editor).editors.push(editor);
    }
    for (const [path, gutter] of gutters) {
      if (docs.editorDocument(path)?.version === gutter.version) request(fileUri(path)).gutter = gutter;
    }
    for (const key of jobs.keys()) if (!requested.has(key)) stop(key);
    for (const [key, { uri, handles, editors, gutter }] of requested) {
      const doc = snapshot(uri);
      const comparison = docs.comparisonOf(editors[0]);
      const original = comparison?.original;
      // Attaching another consumer to a pending/finished document must not
      // ask the provider or its content resolver for the same revision twice.
      const signature = JSON.stringify([generation, doc?.version, doc?.languageId, original,
        comparison?.diffVersion, docs.virtual.get(original)?.version]);
      const consumers = JSON.stringify([handles, editors, gutter?.session]);
      let job = jobs.get(key);
      if (job?.signature !== signature) {
        stop(key);
        const source = new CancellationTokenSource();
        const read = createReader(uri, doc, source.token, original);
        job = { signature, source, read, sentHandles: new Set(), sentEditors: new Set() };
        jobs.set(key, job);
      }
      if (job.consumers === consumers) continue;
      job.consumers = consumers;
      // A hidden editor can be recreated with the same ID. Only that editor
      // needs a fresh notification when it returns to the visible layout.
      for (const id of job.sentEditors) if (!editors.includes(id)) job.sentEditors.delete(id);
      for (const id of job.sentHandles) if (!handles.includes(id)) job.sentHandles.delete(id);
      if (!gutter) job.sentSession = undefined;
      job.gutter = gutter;
      clearTimeout(job.timer);
      job.timer = setTimeout(() => dispatch(publish()), 100);
      async function publish() {
        const entries = await job.read(!!gutter || editors.length > 0);
        if (jobs.get(key) !== job || job.consumers !== consumers || snapshot(uri)?.version !== doc?.version) return;
        const primary = entries.find(t => t.primary)?.info;
        const inline = entries.find(t => t.nativeDiff)?.info;
        // A clean original ([]) is authoritative. Only absence of a usable
        // baseline (null) allows the native Git index fallback.
        if (gutter && job.sentSession !== gutter.session) {
          job.sentSession = gutter.session;
          sendGutter(gutter, entries.find(t => t.primary) ?? entries[0], doc.text);
        }
        const updates = [];
        for (const handle of handles) if (!job.sentHandles.has(handle)) {
          job.sentHandles.add(handle);
          updates.push(ext.ExtHostQuickDiff.$acceptSourceControlDiffInformation(handle, primary));
        }
        const editorEntries = entries.filter(t => !inline || !t.primary).map(t => t.info);
        for (const editor of editors) if (!job.sentEditors.has(editor) && docs.visibleEditors().has(editor)) {
          job.sentEditors.add(editor);
          updates.push(ext.ExtHostEditors.$acceptEditorDiffInformation(editor, editorEntries));
        }
        await Promise.all(updates);
      }
    }
  }

  function gutter({ path, session, version, ignoreTrimWhitespace, fresh }) {
    if (fresh) originals.delete(path);
    if (version != null) gutters.set(path, { path, session, version, ignoreTrimWhitespace });
    else if (gutters.get(path)?.session === session) {
      gutters.delete(path);
      originals.delete(path);
    }
    schedule();
  }

  function sendGutter({ path, session, ignoreTrimWhitespace }, entry, text) {
    const ranges = (ignoreTrimWhitespace && entry ? changes(entry.before, text, true) : entry?.info.changes) ?? null;
    if (!ranges) {
      originals.delete(path);
      return send({ type: 'scmGutter', session, ranges });
    }
    const original = originals.get(path) === entry.before ? undefined : entry.before;
    originals.set(path, entry.before);
    const resource = entry.info.original.toString(), menu = titles.number(changeKeys(resource));
    titles.flush();
    send({ type: 'scmGutter', session, ranges, label: entry.label, original, resource, menu });
  }

  // Line ranges that differ from source control. Null means that it has no
  // earlier version. An extension's provider comes before the local Git index.
  async function modifiedLines(doc, token) {
    const uri = resource(doc);
    let before;
    for (const { primary, provider, valid } of choices(uri, doc.languageId)) {
      if (!primary) continue;
      const original = URI.revive(await provider.resolve(uri, token));
      if (original && valid()) before = await diff.source(original);
      if (before !== undefined) break;
    }
    if (before === undefined && isAnyFile(keyOf(uri))) {
      const { ok, value } = await request({ type: 'gitOriginal', path: keyOf(uri) }, token);
      if (ok && typeof value === 'string') before = value;
    }
    return before === undefined ? null : changes(before, doc.text) ?? [];
  }

  async function getDiffInformation(editor) {
    const doc = docs.editorDocument(editor);
    if (!doc || !docs.visibleEditors().has(editor)) return [];
    const uri = resource(doc);
    const key = jobKey(uri, editor);
    const cached = jobs.get(key);
    const source = cached ? undefined : new CancellationTokenSource();
    try {
      const read = cached?.read ?? createReader(uri, doc, source.token, docs.comparisonOf(editor)?.original);
      const entries = await read();
      if (cached && jobs.get(key) !== cached) return [];
      if (!docs.visibleEditors().has(editor) || snapshot(uri)?.version !== doc.version) return [];
      return (entries.find(t => t.nativeDiff || t.primary)?.info.changes ?? []).map(legacy);
    } finally { source?.dispose(); }
  }

  return {
    schedule, getDiffInformation, gutter, modifiedLines,
    shutdown() { unsubscribe(); for (const key of jobs.keys()) stop(key); },
    service: {
      $createSourceControlDiffInformation(handle, resource) {
        observers.set(handle, URI.revive(resource));
        schedule();
      },
      $disposeSourceControlDiffInformation(handle) { observers.delete(handle); schedule(); },
    },
  };
}
