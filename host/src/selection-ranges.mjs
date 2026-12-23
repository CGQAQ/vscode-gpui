import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { firstNonWhitespaceIndex, lastNonWhitespaceIndex } from 'vs/base/common/strings.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { DEFAULT_WORD_REGEXP, getWordAtText } from 'vs/editor/common/core/wordHelper.js';
import { WordSelectionRangeProvider } from 'vs/editor/contrib/smartSelect/browser/wordSelections.js';
import { documentSettings } from './settings.mjs';
import { EditPositions } from './text-edits.mjs';
import { resourceOf } from './texts.mjs';

const nativeLimit = 256;

// The pinned word provider handles camelCase, underscores and whitespace.
// Supply only its read-only text model surface, without loading editor UI.
function wordModel(text) {
  const lines = new Map();
  function line(n) {
    if (!lines.has(n)) {
      const start = text.offset(n, 1);
      lines.set(n, text.text.slice(start, start + text.getLineLength(n)));
    }
    return lines.get(n);
  }
  return {
    getWordAtPosition: p => getWordAtText(p.column, DEFAULT_WORD_REGEXP, line(p.lineNumber), 0),
    getFullModelRange: () => text.textLength.toRange(),
    getLineLength: n => text.getLineLength(n),
    getLineMaxColumn: n => text.getLineLength(n) + 1,
    getLineFirstNonWhitespaceColumn: n => firstNonWhitespaceIndex(line(n)) + 1,
    getLineLastNonWhitespaceColumn(n) {
      const last = lastNonWhitespaceIndex(line(n));
      return last < 0 ? 0 : last + 2;
    },
  };
}

// Sort inner ranges first as in Code OSS smartSelect.ts. Two providers
// can overlap without either being a valid parent of the other.
function chain(text, model, pos, candidates, spaces) {
  const ranges = [];
  for (const { range } of candidates) {
    if (!Range.isIRange(range) || !Range.containsPosition(range, pos)) continue;
    try {
      text.offset(range.startLineNumber, range.startColumn);
      text.offset(range.endLineNumber, range.endColumn);
    } catch { continue; }
    ranges.push(Range.lift(range));
  }
  ranges.sort((a, b) => b.startLineNumber - a.startLineNumber || b.startColumn - a.startColumn ||
    a.endLineNumber - b.endLineNumber || a.endColumn - b.endColumn);
  const result = [];
  let previous = Range.fromPositions(pos);
  const add = range => {
    if (range.containsRange(previous) && !range.equalsRange(previous)) {
      result.push(range);
      previous = range;
    }
  };
  for (const range of ranges) {
    if (!range.containsRange(previous)) continue;
    const { startLineNumber: start, endLineNumber: end } = previous;
    if (spaces && (start !== range.startLineNumber || end !== range.endLineNumber)) {
      const first = model.getLineFirstNonWhitespaceColumn(start);
      const last = model.getLineLastNonWhitespaceColumn(end);
      if (first && last) {
        const trimmed = new Range(start, first, end, last);
        if (range.containsRange(trimmed)) add(trimmed);
      }
      const full = new Range(start, 1, end, model.getLineMaxColumn(end));
      if (range.containsRange(full)) add(full);
    }
    add(range);
  }
  return result;
}

export function createSelectionRanges({ ext, docs, active, activate, providers, send, configuration }) {
  const registry = new Map();
  let pending;

  async function query(doc, positions, state) {
    if (!positions.length) return [];
    const text = new EditPositions(doc.text);
    for (const p of positions) text.offset(p.lineNumber, p.column, 'selection');
    await activate('onLanguage:' + doc.languageId);
    if (state?.source.token.isCancellationRequested) return [];
    const uri = resourceOf(doc.path);
    const groups = await Promise.all(providers(registry, doc).map(async handle => {
      const source = state && new CancellationTokenSource(state.source.token);
      state?.queries.set(handle, source);
      try {
        const ranges = await ext.ExtHostLanguageFeatures.$provideSelectionRanges(
          handle, uri, positions, source?.token ?? CancellationToken.None);
        if (registry.has(handle) && ranges?.length === positions.length) return ranges;
      } catch (error) {
        if (!source?.token.isCancellationRequested) console.warn(error);
      } finally {
        state?.queries.delete(handle);
        source?.dispose();
      }
      return [];
    }));
    if (state?.source.token.isCancellationRequested) return [];
    const model = wordModel(text);
    // The settings are for the command. The API always gives every range.
    const settings = state && documentSettings(configuration, doc);
    const on = key => settings?.getValue('editor.smartSelect.' + key) !== false;
    const spaces = on('selectLeadingAndTrailingWhitespace');
    return new WordSelectionRangeProvider(on('selectSubwords')).provideSelectionRanges(model, positions).map((fallback, i) => {
      const ranges = groups.flatMap(group => (state ? group[i]?.slice(0, 2048) : group[i]) ?? []);
      const nested = chain(text, model, positions[i], fallback.concat(ranges), spaces);
      // An empty file has no larger native selection, but the API still
      // promises a SelectionRange for each requested position.
      if (!state && !nested.length) nested.push(model.getFullModelRange());
      return nested;
    });
  }

  function cancel() {
    pending?.source.cancel();
    pending = undefined;
  }

  function fresh({ event, text, languageId, anchor, caret }) {
    const doc = docs.get(event.path);
    const same = (a, b) => a?.line === b?.line && a?.character === b?.character;
    return doc && event.path === active() && doc.version === event.version &&
      doc.text === text && doc.languageId === languageId &&
      same(doc.anchor, anchor) && same(doc.activePosition, caret);
  }

  async function request(event) {
    cancel();
    const { path, session, version, position } = event;
    const doc = docs.get(path);
    const reply = { type: 'selectionRanges', path, session, version, position, items: [] };
    if (!doc || active() !== path || doc.version !== version) return send(reply);
    const state = pending = {
      event, text: doc.text, languageId: doc.languageId, anchor: doc.anchor, caret: doc.activePosition,
      source: new CancellationTokenSource(), queries: new Map(),
    };
    try {
      const [ranges] = await query(doc, [{ lineNumber: position.line + 1, column: position.character + 1 }], state);
      if (pending !== state || !fresh(state)) return;
      // Retain the outermost range even when an extension returns a deep tree.
      if (ranges.length > nativeLimit) ranges.splice(nativeLimit - 1, ranges.length - nativeLimit);
      reply.items = ranges.map(range => ({
        start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
        end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
      }));
    } finally {
      state.source.dispose();
      if (pending === state) {
        pending = undefined;
        send(reply);
      }
    }
  }

  return {
    services: {
      $registerSelectionRangeProvider(handle, selector) { registry.set(handle, selector); },
    },
    unregister(handle) {
      registry.delete(handle);
      pending?.queries.get(handle)?.cancel();
    },
    request, cancel,
    dismiss({ session }) { if (session === pending?.event.session) cancel(); },
    invalidate() { if (pending && !fresh(pending)) cancel(); },
    async execute(resource, positions) {
      const uri = URI.revive(resource);
      const doc = docs.at(uri);
      return doc ? query(doc, positions) : [];
    },
  };
}
