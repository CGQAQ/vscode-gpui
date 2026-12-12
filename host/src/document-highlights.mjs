import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { DocumentHighlightKind as Kind } from 'vs/editor/common/languages.js';
import { EditPositions } from './text-edits.mjs';

const limit = 5000;
const origin = { line: 0, character: 0 };
const same = (a, b) => a.line === b.line && a.character === b.character;

function* unique(items) {
  const seen = new Set();
  for (const item of items) {
    if (!Range.isIRange(item?.range)) continue;
    const { startLineNumber: a, startColumn: b, endLineNumber: c, endColumn: d } = item.range;
    const key = [a, b, c, d].join(':');
    if (seen.has(key)) continue;
    seen.add(key);
    yield item;
  }
}

function display(items, text) {
  if (!items?.length) return [];
  const positions = new EditPositions(text);
  const ranges = [];
  for (const { range, kind = Kind.Text } of unique(items)) {
    const { startLineNumber: a, startColumn: b, endLineNumber: c, endColumn: d } = range;
    if (kind !== Kind.Text && kind !== Kind.Read && kind !== Kind.Write) continue;
    try {
      if (positions.offset(a, b) >= positions.offset(c, d)) continue;
    } catch { continue; } // Reject offsets outside a line or inside a surrogate pair.
    ranges.push({ range, kind });
    if (ranges.length === limit) break;
  }
  // The Code OSS and extension enums start at zero. GPUI uses LSP values.
  return ranges.sort((a, b) => Range.compareRangesUsingStarts(a.range, b.range)).map(({ range, kind }) => ({
    kind: kind + 1,
    start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
    end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
  }));
}

export function createDocumentHighlights({ ext, docs, active, activate, providers, send, configuration }) {
  const registry = new Map();
  let pending;

  function cancel() {
    const state = pending;
    pending = undefined;
    for (const source of state?.queries.values() ?? []) source.cancel();
  }

  function fresh({ event, text, languageId, anchor }) {
    const doc = docs.get(event.path);
    return doc && active() === event.path && doc.version === event.version &&
      doc.languageId === languageId && doc.text === text && same(doc.anchor ?? origin, anchor) &&
      same(doc.activePosition ?? doc.anchor ?? origin, event.position);
  }

  async function query(doc, position, state) {
    const { defaults, userLocal, workspace } = configuration;
    const settings = defaults.merge(userLocal, workspace).override(doc.languageId);
    // An explicit extension API query is independent of the editor's decorations.
    if (state && settings.getValue('editor.occurrencesHighlight') === 'off') return;
    await activate('onLanguage:' + doc.languageId);
    const uri = URI.file(doc.path);
    const handles = providers(registry, doc);
    async function provide(handle) {
      if (!registry.has(handle) || (state && pending !== state)) return;
      const source = state && new CancellationTokenSource();
      state?.queries.set(handle, source);
      try {
        const value = await ext.ExtHostLanguageFeatures.$provideDocumentHighlights(
          handle, uri, position, source?.token ?? CancellationToken.None);
        if (registry.has(handle) && Array.isArray(value)) return value;
      } catch (error) {
        if (!source?.token.isCancellationRequested) console.warn(error);
      } finally {
        source?.dispose();
        state?.queries.delete(handle);
      }
    }
    if (settings.getValue('editor.occurrencesHighlightFromAllProviders') === true) {
      const results = (await Promise.all(handles.map(provide))).filter(Array.isArray);
      if (!results.length) return;
      return state ? results.flat() : [...unique(results.flat())];
    }
    // An empty array is an authoritative answer. Only fall through when the
    // provider declines, fails or is unregistered while answering.
    for (const handle of handles) {
      const value = await provide(handle);
      if (value !== undefined) return value;
    }
  }

  async function request(event) {
    cancel();
    const { session, path, version, position } = event;
    const doc = docs.get(path);
    const state = pending = {
      event, text: doc?.text, languageId: doc?.languageId, anchor: doc?.anchor ?? origin, queries: new Map(),
    };
    let items = [];
    try {
      if (!fresh(state)) return;
      const result = await query(doc, { lineNumber: position.line + 1, column: position.character + 1 }, state);
      if (pending === state && fresh(state)) items = display(result, doc.text);
    } finally {
      if (pending === state) {
        pending = undefined;
        send({ type: 'documentHighlights', session, path, version, position, items });
      }
    }
  }

  return {
    services: {
      $registerDocumentHighlightProvider(handle, selector) {
        registry.set(handle, selector);
        send({ type: 'highlightProviders', enabled: true });
      },
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      cancel();
      send({ type: 'highlightProviders', enabled: registry.size > 0 });
    },
    request, cancel,
    dismiss({ session }) { if (session === pending?.event.session) cancel(); },
    invalidate() { if (pending && !fresh(pending)) cancel(); },
    refresh() {
      cancel();
      if (registry.size) send({ type: 'highlightProviders', enabled: true });
    },
    async execute(resource, position) {
      const uri = URI.revive(resource);
      const doc = uri?.scheme === 'file' && docs.get(uri.fsPath);
      if (doc) return query(doc, position);
    },
  };
}
