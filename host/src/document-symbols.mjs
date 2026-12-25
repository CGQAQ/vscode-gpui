import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { SymbolKind, SymbolTag } from 'vs/editor/common/languages.js';
import { EditPositions } from './text-edits.mjs';
import { resourceOf } from './texts.mjs';

/** The kind of a row for all symbols of a provider. Those before it are symbols and cells. */
const PROVIDER = 29;

const display = (value, limit) => typeof value === 'string'
  ? value.slice(0, limit).replace(/[\u0000-\u001f]/g, ' ').trim().toWellFormed() : '';

// Match OutlineModel's document order, with enclosing symbols first at
// equal start positions. Navigate to the narrower selection, not the body.
function documentOrder({ range: a }, { range: b }) {
  return a.startLineNumber - b.startLineNumber || a.startColumn - b.startColumn ||
    b.endLineNumber - a.endLineNumber || b.endColumn - a.endColumn;
}

function isSymbol({ kind, range, selectionRange }) {
  return Number.isInteger(kind) && kind >= SymbolKind.File && kind <= SymbolKind.TypeParameter &&
    Range.isIRange(range) && Range.isIRange(selectionRange) && Range.containsRange(range, selectionRange);
}

// The Outline view keeps the hierarchy: every symbol comes with its depth and
// before the ones in it. A symbol that cannot be shown leaves its place to them.
function outline(roots, text) {
  const positions = new EditPositions(text);
  const items = [];
  let remaining = 10000;
  function span(range) {
    const { startLineNumber: sl, startColumn: sc, endLineNumber: el, endColumn: ec } = range;
    if (positions.offset(sl, sc) > positions.offset(el, ec)) throw new Error('Inverted range');
    return [{ line: sl - 1, character: sc - 1 }, { line: el - 1, character: ec - 1 }];
  }
  function visit(symbols, depth) {
    for (const symbol of symbols) {
      if (--remaining < 0 || items.length >= 5000) return;
      const name = display(symbol.name, 256);
      let inside = depth;
      if (name && isSymbol(symbol)) {
        try {
          const body = span(symbol.range);
          const [start, end] = span(symbol.selectionRange);
          items.push({
            depth, kind: symbol.kind, name, body, start, end, detail: display(symbol.detail, 512) || undefined,
            deprecated: symbol.tags?.includes(SymbolTag.Deprecated) || undefined,
          });
          inside++;
        } catch { /* Ignore a provider's invalid UTF-16 range. */ }
      }
      if (symbol.children?.length && depth < 64) visit(symbol.children, inside);
    }
  }
  visit(roots, 0);
  return items;
}

/** With several providers, each one has its symbols in a row with its name. */
function grouped(groups, text) {
  if (groups.length < 2) return outline(groups[0]?.symbols ?? [], text);
  return groups.flatMap(({ label, symbols }) => {
    const items = outline(symbols, text).map(item => ({ ...item, depth: item.depth + 1 }));
    if (!items.length) return [];
    const [{ start, body: [from] }] = items;
    const to = items.reduce((last, { body: [, end] }) => (end.line - last.line || end.character - last.character) > 0 ? end : last, from);
    const name = display(label, 256) || 'Unknown Outline Provider';
    return [{ depth: 0, kind: PROVIDER, name, body: [from, to], start, end: start }, ...items];
  });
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
      if (name && isSymbol(symbol)) {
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
  const registry = new Map(), labels = new Map();
  let pending;
  const listeners = [];
  // Visible editors observe outlines independently of the navigation picker.
  // A split may continue to be visible after its sibling takes focus. The
  // Outline view observes one more, with every symbol in it, and so do the
  // breadcrumbs of each group.
  const outlines = new Map();
  const observer = ({ view, session }) => view === 'crumbs' ? 'crumbs' + session : view ? 'view' : session;

  const ordered = symbols => symbols.filter(s => Range.isIRange(s?.range))
    .sort((a, b) => Range.compareRangesUsingStarts(a.range, b.range));

  /** What each provider has found, if that is something. */
  async function groups(doc, state) {
    await activate('onLanguage:' + doc.languageId);
    if (state?.source.token.isCancellationRequested) return [];
    const uri = resourceOf(doc.path);
    const found = await Promise.all(providers(registry, doc).map(async handle => {
      const source = state && new CancellationTokenSource(state.source.token);
      state?.queries.set(handle, source);
      try {
        const symbols = await ext.ExtHostLanguageFeatures.$provideDocumentSymbols(
          handle, uri, source?.token ?? CancellationToken.None);
        if (registry.has(handle) && Array.isArray(symbols)) return { label: labels.get(handle), symbols: ordered(symbols) };
      } catch (error) {
        if (!source?.token.isCancellationRequested) console.warn(error);
      } finally {
        state?.queries.delete(handle);
        source?.dispose();
      }
    }));
    return found.filter(group => group?.symbols.length);
  }

  // The public command consumes the original hierarchy. The upstream
  // adapter already converts legacy SymbolInformation[] to a symbol tree.
  const query = async (doc, state) => ordered((await groups(doc, state)).flatMap(group => group.symbols));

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

  function removeOutline(event) {
    const key = observer(event);
    const previous = outlines.get(key);
    outlines.delete(key);
    previous?.source.dispose(true);
  }

  async function observe({ session, path, version, view }) {
    if (!Number.isSafeInteger(session)) return;
    const event = { session, path, version, view };
    removeOutline(event);
    const doc = docs.get(path);
    if (!doc || doc.version !== version) return;
    const state = {
      event, languageId: doc.languageId, text: doc.text,
      source: new CancellationTokenSource(), queries: new Map(),
    };
    outlines.set(observer(event), state);
    const valid = () => outlines.get(observer(event)) === state && freshOutline(state);
    let ranges = [];
    let items = [];
    try {
      const found = await groups(doc, state);
      if (valid() && view) {
        items = grouped(found, state.text);
      } else if (valid()) {
        ranges = flatten(ordered(found.flatMap(group => group.symbols)), state.text, true)
          .filter(item => item.start.line < item.body[1].line)
          .map(item => [item.start.line, item.body[1].line]);
      }
    } catch {
      // Native folds and indentation remain available if activation fails.
    } finally {
      if (valid()) send(view ? { type: 'outline', session, path, version, items, crumbs: view === 'crumbs' || undefined } : { type: 'stickyOutline', session, path, version, ranges });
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
        const { view, ...rest } = event;
        // The view keeps its rows until the new ones are there.
        if (!view) send({ type: 'stickyOutline', ...rest, ranges: [] });
        void observe(event);
      }
    });
  }

  function changed() {
    refreshOutlines();
    for (const listener of listeners) listener();
  }

  return {
    services: {
      $registerDocumentSymbolProvider(handle, selector, label) {
        registry.set(handle, selector);
        labels.set(handle, label);
        changed();
      },
    },
    unregister(handle) {
      labels.delete(handle);
      if (registry.delete(handle)) changed();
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
    inCell: async doc => outline(await query(doc), doc.text),
    onChange(listener) { listeners.push(listener); },
    async execute(resource) {
      const uri = URI.revive(resource);
      const doc = docs.at(uri);
      return doc ? query(doc) : [];
    },
  };
}
