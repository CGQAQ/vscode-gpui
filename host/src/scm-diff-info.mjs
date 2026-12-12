// Proposed APIs use half-open, one-based ranges, except for the older
// registerDiffInformationCommand API, where an empty side ends at zero.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { DefaultLinesDiffComputer } from 'vs/editor/common/diff/defaultLinesDiffComputer/defaultLinesDiffComputer.js';

function legacy([a, b, c, d]) {
  return {
    originalStartLineNumber: a === b ? a - 1 : a, originalEndLineNumber: a === b ? 0 : b - 1,
    modifiedStartLineNumber: c === d ? c - 1 : c, modifiedEndLineNumber: c === d ? 0 : d - 1,
  };
}

const computer = new DefaultLinesDiffComputer();
function changes(before, after) {
  // Automatic computation runs in the extension host. Keep it bounded and
  // decline partial results when the upstream diff algorithm times out.
  if (before.length + after.length > 2 * 1024 * 1024) return;
  // A file consisting mostly of newlines can create millions of line objects.
  for (const value of [before, after]) {
    let count = 1;
    for (const _ of value.matchAll(/\r\n?|\n/g)) if (++count > 100_000) return;
  }
  const result = computer.computeDiff(before.split(/\r\n?|\n/), after.split(/\r\n?|\n/),
    { maxComputationTimeMs: 100, ignoreTrimWhitespace: false, computeMoves: false });
  if (result.hitTimeout) return;
  return result.changes.map(({ original: a, modified: b }) =>
    [a.startLineNumber, a.endLineNumberExclusive, b.startLineNumber, b.endLineNumberExclusive]);
}

export function createDiffInformation({ ext, docs, diff, choices, watchEditors, dispatch, send }) {
  const observers = new Map();
  const jobs = new Map();
  const gutters = new Map();
  let generation = 0;

  // An editor can show a comparison alongside a normal view of the same
  // resource. Their original revisions and command results can differ.
  const jobKey = (uri, editor) => editor?.startsWith('diff:') ? '\0' + editor : uri.toString();
  docs.virtual.onChange(uri => schedule(diff.active()?.original === uri.toString()));

  function snapshot(uri) {
    return uri.scheme === 'file' ? docs.editorDocument(uri.fsPath) : docs.virtual.get(uri.toString());
  }

  async function compute(uri, doc, token, editor) {
    const targets = choices(uri, doc.languageId).filter(t => editor || t.primary);
    if (editor?.startsWith('diff:') && diff.active()?.modified === uri.toString()) {
      const original = URI.parse(diff.active().original);
      targets.unshift({ nativeDiff: true, provider: { resolve: () => original }, valid: () => true });
    }
    const entries = await Promise.all(targets.map(async ({ primary, nativeDiff, provider, valid }) => {
      try {
        const original = URI.revive(await provider.resolve(uri, token));
        if (!original || !valid() || token.isCancellationRequested) return;
        const cached = nativeDiff && docs.virtual.get(original.toString());
        const before = cached?.text ?? await diff.source(original);
        if (!valid() || token.isCancellationRequested) return;
        const lines = changes(before, doc.text);
        if (lines) return { primary, nativeDiff, info: { original, modified: uri, changes: lines, documentVersion: doc.version } };
      } catch {
        // A missing original or an unavailable provider doesn't invalidate
        // results from unrelated comparisons.
      }
    }));
    return entries.filter(Boolean);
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
    for (const [handle, uri] of observers) {
      const key = uri.toString();
      if (!requested.has(key)) requested.set(key, { uri, handles: [] });
      requested.get(key).handles.push(handle);
    }
    if (watchEditors) for (const editor of docs.visibleEditors().keys()) {
      const doc = docs.editorDocument(editor);
      if (!doc) continue;
      const uri = doc.uri ?? URI.file(editor);
      const key = jobKey(uri, editor);
      if (!requested.has(key)) requested.set(key, { uri, handles: [] });
      requested.get(key).editor = editor;
    }
    for (const [editor, gutter] of gutters) {
      const doc = docs.editorDocument(editor);
      if (doc?.version !== gutter.version) continue;
      const uri = URI.file(editor);
      const key = jobKey(uri, editor);
      if (!requested.has(key)) requested.set(key, { uri, handles: [] });
      Object.assign(requested.get(key), { editor, gutter });
    }
    for (const key of jobs.keys()) if (!requested.has(key)) stop(key);
    for (const [key, { uri, handles, editor, gutter }] of requested) {
      const doc = snapshot(uri);
      const original = editor?.startsWith('diff:') && diff.active()?.original;
      // Attaching another consumer to a pending/finished document must not
      // ask the provider or its content resolver for the same revision twice.
      const signature = JSON.stringify([generation, doc?.version, doc?.languageId, editor, original]);
      const consumers = JSON.stringify([handles, gutter?.session]);
      let job = jobs.get(key);
      if (job?.signature !== signature) {
        if (job?.gutter && job.gutter.session === gutter?.session) {
          send({ type: 'scmGutter', session: gutter.session, ranges: [] });
        }
        stop(key);
        const source = new CancellationTokenSource();
        let pending;
        const read = () => pending ??= doc ? compute(uri, doc, source.token, editor) : Promise.resolve([]);
        job = { signature, source, read };
        jobs.set(key, job);
      }
      if (job.consumers === consumers) continue;
      job.consumers = consumers;
      job.gutter = gutter;
      clearTimeout(job.timer);
      job.timer = setTimeout(() => dispatch(publish()), 100);
      async function publish() {
        const entries = await job.read();
        if (jobs.get(key) !== job || job.consumers !== consumers || snapshot(uri)?.version !== doc?.version) return;
        const primary = entries.find(t => t.primary)?.info;
        const inline = entries.find(t => t.nativeDiff)?.info;
        // A clean original ([]) is authoritative. Only absence of a usable
        // baseline (null) allows the native Git index fallback.
        if (gutter) send({ type: 'scmGutter', session: gutter.session,
          ranges: (primary ?? entries[0]?.info)?.changes ?? null });
        const updates = handles.map(handle => ext.ExtHostQuickDiff.$acceptSourceControlDiffInformation(handle, primary));
        if (watchEditors && editor && docs.visibleEditors().has(editor)) {
          const editorEntries = entries.filter(t => !inline || !t.primary);
          updates.push(ext.ExtHostEditors.$acceptEditorDiffInformation(editor, editorEntries.map(t => t.info)));
        }
        await Promise.all(updates);
      }
    }
  }

  function gutter({ path, session, version }) {
    if (version != null) gutters.set(path, { session, version });
    else if (gutters.get(path)?.session === session) gutters.delete(path);
    schedule();
  }

  async function getDiffInformation(editor) {
    const doc = docs.editorDocument(editor);
    if (!doc || !docs.visibleEditors().has(editor)) return [];
    const uri = doc.uri ?? URI.file(editor);
    const key = jobKey(uri, editor);
    const cached = jobs.get(key);
    const source = cached ? undefined : new CancellationTokenSource();
    try {
      const entries = await (cached ? cached.read() : compute(uri, doc, source.token, editor));
      if (cached && jobs.get(key) !== cached) return [];
      if (!docs.visibleEditors().has(editor) || snapshot(uri)?.version !== doc.version) return [];
      return (entries.find(t => t.nativeDiff || t.primary)?.info.changes ?? []).map(legacy);
    } finally { source?.dispose(); }
  }

  return {
    schedule, getDiffInformation, gutter,
    shutdown() { docs.virtual.onChange(undefined); for (const key of jobs.keys()) stop(key); },
    service: {
      $createSourceControlDiffInformation(handle, resource) {
        observers.set(handle, URI.revive(resource));
        schedule();
      },
      $disposeSourceControlDiffInformation(handle) { observers.delete(handle); schedule(); },
    },
  };
}
