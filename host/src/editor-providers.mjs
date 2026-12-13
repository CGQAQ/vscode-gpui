import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Position } from 'vs/editor/common/core/position.js';
import { Range } from 'vs/editor/common/core/range.js';
import { TextEdit, TextReplacement } from 'vs/editor/common/core/edits/textEdit.js';
import { TextLength } from 'vs/editor/common/core/text/textLength.js';
import { inlineHints } from './debug/inline-values.mjs';
import { EditPositions } from './text-edits.mjs';

const valuesCommand = '_executeInlineValueProvider';
const formatCommand = '_executeFormatOnTypeProvider';
const linkedCommand = '_executeLinkedEditingProvider';
const none = CancellationToken.None;

// Keep the caret after the trigger and any auto-inserted indentation. A
// replacement spanning the caret maps to a range rather than one position.
function mapCaret(pos, edits) {
  const replacements = edits.map(({ range, text }) =>
    new TextReplacement(Range.lift(range), (text ?? '').replace(/\r\n|\r/g, '\n')));
  const mapped = TextEdit.fromParallelReplacementsUnsorted(replacements).mapPosition(pos);
  let end = mapped instanceof Range ? mapped.getEndPosition() : mapped;
  for (const { range, text } of replacements) {
    if (range.isEmpty() && range.getStartPosition().equals(pos)) end = TextLength.ofText(text).addToPosition(end);
  }
  return { line: end.lineNumber - 1, character: end.column - 1 };
}

// Reuse the editor's linked snippet fields for manual linked editing. The
// buffer is unchanged. Tab leaves all mirrors at the original symbol's end.
function linkedStops(text, ranges, position) {
  if (!ranges || ranges.length < 2 || ranges.length > 511) return;
  const positions = new EditPositions(text.replace(/\r\n/g, '\n'));
  const caret = positions.offset(position.lineNumber, position.column);
  const stops = ranges.map(range => ({
    index: 1,
    start: positions.offset(range.startLineNumber, range.startColumn),
    end: positions.offset(range.endLineNumber, range.endColumn),
  })).sort((a, b) => a.start - b.start);
  const original = stops.find(s => s.start <= caret && caret <= s.end);
  if (!original) return;
  const word = positions.text.slice(original.start, original.end);
  if (!word || word.includes('\n') || stops.some(({ start, end }, i) =>
    (i && stops[i - 1].end >= start) || positions.text.slice(start, end) !== word)) return;
  return [...stops, { index: 0, start: original.end, end: original.end }];
}

export function createEditorProviders(context) {
  const { ext, docs, activate, providers, active, configuration, edit, request, send, inlayHints } = context;
  const features = ext.ExtHostLanguageFeatures;
  const values = new Map(), events = new Map();
  const formatters = new Map(), triggers = new Map();
  const linked = new Map();
  let pending, revision = 0;

  function fresh(doc) {
    const next = docs.get(doc.path);
    return next?.version === doc.version && next.languageId === doc.languageId && next.text === doc.text;
  }

  function settings(doc) {
    const { defaults, userLocal, workspace } = configuration;
    return defaults.merge(userLocal, workspace).override(doc.languageId);
  }

  async function inlineValues(doc, range, frame) {
    const uri = URI.file(doc.path);
    const start = revision;
    const lists = await Promise.all(providers(values, doc).map(async handle => {
      const items = await features.$provideInlineValues(handle, uri, range, frame, none);
      return values.has(handle) ? items ?? [] : [];
    }));
    return start === revision && fresh(doc) ? lists.flat() : [];
  }

  inlayHints.setInlineProvider(async (doc, range, positions, frame, parent) => {
    const mode = settings(doc).getValue('debug.inlineValues');
    if (mode !== 'auto' && mode !== 'on' && mode !== true) return [];
    try {
      await activate('onLanguage:' + doc.languageId);
      if (!fresh(doc) || parent.isCancellationRequested || !frame.current()) return [];
      const handles = providers(values, doc);
      if (!handles.length && mode === 'auto') return [];
      return await inlineHints({ doc, range, positions, frame, parent, handles, features });
    } catch (error) {
      if (!parent.isCancellationRequested) console.warn(error);
      return [];
    }
  });

  async function linkedRanges(doc, pos) {
    for (const handle of providers(linked, doc)) {
      try {
        const result = await features.$provideLinkedEditingRanges(handle, URI.file(doc.path), pos, none);
        if (!fresh(doc)) return;
        if (result?.ranges.length && linked.has(handle)) return result;
      } catch (error) {
        console.warn(error);
      }
    }
  }

  async function linkedEditing() {
    const doc = docs.get(active());
    const unavailable = () => send({ type: 'message', level: 'info', text: 'No linked ranges at this position.' });
    if (!doc) return unavailable();
    const caret = doc.activePosition ?? { line: 0, character: 0 };
    const anchor = doc.anchor ?? caret;
    const pos = new Position(caret.line + 1, caret.character + 1);
    const same = (a, b) => a.line === b?.line && a.character === b.character;
    const current = () => active() === doc.path && fresh(doc)
      && same(caret, docs.get(doc.path).activePosition ?? { line: 0, character: 0 })
      && same(anchor, docs.get(doc.path).anchor ?? caret);
    await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
    if (!current()) return;
    const result = await linkedRanges(doc, pos);
    if (!current()) return;
    const tabstops = linkedStops(doc.text, result?.ranges, pos);
    if (!tabstops) return unavailable();
    const selection = { before: [anchor, caret], after: [anchor, caret] };
    await request({ type: 'edit', path: doc.path, version: doc.version, text: doc.text, selection, tabstops });
  }

  async function format(doc, pos, ch, options, token) {
    const [handle] = providers(formatters, doc);
    if (!triggers.get(handle)?.includes(ch)) return;
    if (typeof options?.tabSize !== 'number' || typeof options.insertSpaces !== 'boolean') {
      const config = settings(doc);
      const size = doc.indentation?.tabSize ?? config.getValue('editor.tabSize');
      options = {
        tabSize: Number.isInteger(size) && size > 0 ? size : 4,
        insertSpaces: doc.indentation?.insertSpaces ?? (config.getValue('editor.insertSpaces') !== false),
      };
    }
    try {
      const edits = await features.$provideOnTypeFormattingEdits(handle, URI.file(doc.path), pos, ch, options, token);
      if (!token.isCancellationRequested && formatters.has(handle) && fresh(doc)) return edits;
    } catch (error) {
      if (!token.isCancellationRequested) console.warn(error);
    }
  }

  async function typed(path, version, position, ch) {
    pending?.dispose(true);
    const doc = docs.get(path);
    const same = point => point?.line === position.line && point.character === position.character;
    const current = () => {
      const next = docs.get(path);
      return active() === path && fresh(doc) && same(next.activePosition) && same(next.anchor ?? next.activePosition);
    };
    if (!doc || !position || doc.version !== version || !current() || ![...triggers.values()].some(t => t.includes(ch))) return;
    if (settings(doc).getValue('editor.formatOnType') !== true) return;
    const source = pending = new CancellationTokenSource();
    try {
      const pos = new Position(position.line + 1, position.character + 1);
      const edits = await format(doc, pos, ch, undefined, source.token);
      if (!edits?.length || pending !== source || !current() || settings(doc).getValue('editor.formatOnType') !== true) return;
      const after = mapCaret(pos, edits);
      const selection = { before: [position, position], after: [after, after] };
      await edit(path, version, edits, { selection });
    } finally {
      if (pending === source) pending = undefined;
      source.dispose();
    }
  }

  return {
    services: {
      $registerLinkedEditingRangeProvider(handle, selector) { linked.set(handle, selector); },
      $registerOnTypeFormattingSupport(handle, selector, characters) {
        formatters.set(handle, selector);
        triggers.set(handle, characters);
      },
      $registerInlineValuesProvider(handle, selector, event) {
        values.set(handle, selector);
        if (event != null) events.set(event, handle);
        inlayHints.refreshInlineValues();
      },
      $emitInlineValuesEvent(event) {
        if (events.has(event)) {
          revision++;
          inlayHints.refreshInlineValues();
        }
      },
    },
    unregister(handle) {
      linked.delete(handle);
      formatters.delete(handle);
      triggers.delete(handle);
      if (values.delete(handle)) {
        inlayHints.refreshInlineValues();
        for (const [id, owner] of events) if (owner === handle) events.delete(id);
      }
    },
    typed, linkedEditing,
    api: new Set([valuesCommand, formatCommand, linkedCommand]),
    async execute(id, resource, ...args) {
      const doc = docs.get(URI.revive(resource).fsPath);
      if (!doc) return;
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      if (!fresh(doc)) return id === formatCommand ? undefined : [];
      if (id === valuesCommand) return inlineValues(doc, ...args);
      if (id === linkedCommand) return linkedRanges(doc, ...args);
      return format(doc, args[0], args[1], args[2], none);
    },
  };
}
