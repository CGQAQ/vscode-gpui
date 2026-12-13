import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { SymbolKind } from 'vs/editor/common/languages.js';
import { EditPositions } from './text-edits.mjs';

const display = (value, limit) => typeof value === 'string'
  ? value.slice(0, limit).replace(/[\u0000-\u001f]/g, ' ').trim().toWellFormed() : '';

// Match OutlineModel's document order, with enclosing symbols first at
// equal start positions. Navigate to the narrower selection, not the body.
function documentOrder({ range: a }, { range: b }) {
  return a.startLineNumber - b.startLineNumber || a.startColumn - b.startColumn ||
    b.endLineNumber - a.endLineNumber || b.endColumn - a.endColumn;
}

function flatten(roots, text, includeBody = false) {
  const positions = new EditPositions(text);
  const items = [];
  let remaining = 10000;
  function visit(symbols, ancestry = '', depth = 0) {
    for (const symbol of symbols) {
      if (--remaining < 0 || items.length >= 2000) break;
      const { kind, range, selectionRange: selection } = symbol;
      const name = display(symbol.name, 256);
      const container = ancestry || display(symbol.containerName, 512);
      if (name && Number.isInteger(kind) && kind >= SymbolKind.File && kind <= SymbolKind.TypeParameter &&
          Range.isIRange(selection) && Range.containsRange(range, selection)) {
        const { startLineNumber: sl, startColumn: sc, endLineNumber: el, endColumn: ec } = selection;
        try {
          if (includeBody) {
            positions.offset(range.startLineNumber, range.startColumn);
            positions.offset(range.endLineNumber, range.endColumn);
          }
          if (positions.offset(sl, sc) <= positions.offset(el, ec)) {
            items.push({
              range, kind, name,
              body: includeBody ? [
                { line: range.startLineNumber - 1, character: range.startColumn - 1 },
                { line: range.endLineNumber - 1, character: range.endColumn - 1 },
              ] : undefined,
              detail: display(symbol.detail, 512) || undefined, container: container || undefined,
              start: { line: sl - 1, character: sc - 1 }, end: { line: el - 1, character: ec - 1 },
            });
          }
        } catch { /* Ignore a provider's invalid UTF-16 selection. */ }
      }
      if (symbol.children?.length && depth < 64) {
        const path = container ? container + ' › ' + name : name;
        visit(symbol.children, path.slice(-512).toWellFormed(), depth + 1);
      }
    }
  }
  visit(roots);
  return items.sort(documentOrder).map(({ range, ...item }) => item);
}

export function createDocumentSymbols({ ext, docs, active, activate, providers, send }) {
  const registry = new Map();
  let pending;
  // Visible editors observe outlines independently of the navigation picker.
  // A split may continue to be visible after its sibling takes focus.
  const outlines = new Map();

  async function query(doc, state) {
    await activate('onLanguage:' + doc.languageId);
    if (state?.source.token.isCancellationRequested) return [];
    const uri = URI.file(doc.path);
    const groups = await Promise.all(providers(registry, doc).map(async handle => {
      const source = state && new CancellationTokenSource(state.source.token);
      state?.queries.set(handle, source);
      try {
        const symbols = await ext.ExtHostLanguageFeatures.$provideDocumentSymbols(
          handle, uri, source?.token ?? CancellationToken.None);
        if (registry.has(handle) && Array.isArray(symbols)) return symbols;
      } catch (error) {
        if (!source?.token.isCancellationRequested) console.warn(error);
      } finally {
        state?.queries.delete(handle);
        source?.dispose();
      }
      return [];
    }));
    // The public command consumes the original hierarchy. The upstream
    // adapter already converts legacy SymbolInformation[] to a symbol tree.
    return groups.flat().filter(s => Range.isIRange(s?.range))
      .sort((a, b) => Range.compareRangesUsingStarts(a.range, b.range));
  }

  function cancel() {
    pending?.source.cancel();
    pending = undefined;
  }

  function current(event, customTarget) {
    return event.id === undefined ? active() === event.path : customTarget?.();
  }

  function fresh({ event, text, languageId, customTarget }) {
    const doc = docs.get(event.path);
    return doc && current(event, customTarget) && doc.version === event.version &&
      doc.languageId === languageId && doc.text === text;
  }

  async function request(event, customTarget) {
    cancel();
    const { session, path, version, id } = event;
    const reply = { type: 'documentSymbols', session, path, version, id };
    const doc = docs.get(path);
    if (!doc || !current(event, customTarget) || doc.version !== version) {
      return send({ ...reply, items: [] });
    }
    const state = pending = {
      event, customTarget, text: doc.text, languageId: doc.languageId, source: new CancellationTokenSource(), queries: new Map(),
    };
    let items = [];
    try {
      const roots = await query(doc, state);
      if (pending === state && fresh(state)) items = flatten(roots, doc.text, id !== undefined);
    } finally {
      state.source.dispose();
      // End the loading state even when activation failed.
      if (pending === state) {
        pending = undefined;
        send({ ...reply, items });
      }
    }
  }

  function removeOutline({ session }) {
    const previous = outlines.get(session);
    outlines.delete(session);
    previous?.source.dispose(true);
  }

  async function observe({ session, path, version }) {
    if (!Number.isSafeInteger(session)) return;
    removeOutline({ session });
    const doc = docs.get(path);
    if (!doc || doc.version !== version) return;
    const event = { session, path, version };
    const state = {
      event, languageId: doc.languageId, text: doc.text,
      source: new CancellationTokenSource(), queries: new Map(),
    };
    outlines.set(session, state);
    const valid = () => outlines.get(session) === state && freshOutline(state);
    let ranges = [];
    try {
      const roots = await query(doc, state);
      if (valid()) {
        ranges = flatten(roots, state.text, true)
          .filter(item => item.start.line < item.body[1].line)
          .map(item => [item.start.line, item.body[1].line]);
      }
    } catch {
      // Native folds and indentation remain available if activation fails.
    } finally {
      if (valid()) send({ type: 'stickyOutline', ...event, ranges });
    }
  }

  function freshOutline({ event, languageId, text }) {
    const doc = docs.get(event.path);
    return doc?.version === event.version && doc.languageId === languageId && doc.text === text;
  }

  let scheduled = false;
  function refreshOutlines() {
    if (scheduled || !outlines.size) return;
    scheduled = true;
    queueMicrotask(() => {
      scheduled = false;
      for (const { event } of [...outlines.values()]) {
        send({ type: 'stickyOutline', ...event, ranges: [] });
        void observe(event);
      }
    });
  }

  return {
    services: {
      $registerDocumentSymbolProvider(handle, selector) {
        registry.set(handle, selector);
        refreshOutlines();
      },
    },
    unregister(handle) {
      if (registry.delete(handle)) refreshOutlines();
      pending?.queries.get(handle)?.cancel();
    },
    request, cancel, observe, removeOutline,
    dismiss({ session }) { if (session === pending?.event.session) cancel(); },
    invalidate() {
      if (pending && !fresh(pending)) cancel();
      for (const state of outlines.values()) {
        if (!freshOutline(state)) removeOutline(state.event);
      }
    },
    async execute(resource) {
      const uri = URI.revive(resource);
      const doc = uri?.scheme === 'file' && docs.get(uri.fsPath);
      return doc ? query(doc) : [];
    },
  };
}
