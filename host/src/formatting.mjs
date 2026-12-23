import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { TextEdit, TextReplacement } from 'vs/editor/common/core/edits/textEdit.js';
import { Range } from 'vs/editor/common/core/range.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { trackSelection } from './tracked-edits.mjs';

const documentCommand = '_executeFormatDocumentProvider';
const rangeCommand = '_executeFormatRangeProvider';
const none = CancellationToken.None;

function selection(doc) {
  const anchor = doc.anchor ?? doc.activePosition ?? { line: 0, character: 0 };
  const caret = doc.activePosition ?? anchor;
  return new Range(anchor.line + 1, anchor.character + 1, caret.line + 1, caret.character + 1);
}

// Keep a backwards selection backwards, and adjust its endpoints when
// the formatter changes indentation, line count or the length of a name.
function mapSelection(doc, before, edits) {
  const anchor = doc.anchor ?? doc.activePosition ?? { line: 0, character: 0 };
  const caret = doc.activePosition ?? anchor;
  const original = [anchor, caret];
  if (before.isEmpty()) return { before: original, after: original };
  const edit = TextEdit.fromParallelReplacementsUnsorted(edits.map(({ range, text }) =>
    new TextReplacement(Range.lift(range), (text ?? '').replace(/\r\n|\r/g, '\n'))));
  const result = edit.mapRange(before);
  const after = [
    { line: result.startLineNumber - 1, character: result.startColumn - 1 },
    { line: result.endLineNumber - 1, character: result.endColumn - 1 },
  ];
  if (anchor.line > caret.line || (anchor.line === caret.line && anchor.character > caret.character)) after.reverse();
  return { before: original, after };
}

function currentLine(doc, line) {
  const length = new EditPositions(doc.text).getLineLength(line);
  return new Range(line, 1, line, length + 1);
}

// The first and last line of each change, as ranges to format. A deletion
// stands for the line above it.
function changedRanges(doc, lines) {
  const positions = new EditPositions(doc.text);
  return lines.map(([, , from, to]) => {
    const start = Math.max(1, from === to ? from - 1 : from), end = Math.max(start, to - 1);
    return new Range(start, 1, end, positions.getLineLength(end) + 1);
  });
}

function overlapping(first, second) {
  return first.some(a => second.some(b => Range.intersectRanges(a.range, b.range)));
}

export function createFormatting({ ext, docs, active, activate, providers, edit, options, send, request, configuration }) {
  const features = ext.ExtHostLanguageFeatures;
  const documents = new Map();
  const ranges = new Map();
  const owners = new Map();
  const labels = new Map();
  const multiple = new Set();
  const services = {
    $registerDocumentFormattingSupport(handle, selector, extensionId, name) {
      documents.set(handle, selector);
      labels.set(handle, name);
      owners.set(handle, extensionId.value.toLowerCase());
    },
    $registerRangeFormattingSupport(handle, selector, extensionId, name, supportsRanges) {
      ranges.set(handle, selector);
      labels.set(handle, name);
      owners.set(handle, extensionId.value.toLowerCase());
      if (supportsRanges) multiple.add(handle);
    },
  };

  // Code - OSS offers range providers as whole-document formatters only
  // when their extension has no matching document formatter of its own.
  function ordered(doc, rangeOnly) {
    const rangeHandles = providers(ranges, doc);
    if (rangeOnly) return rangeHandles;
    const handles = providers(documents, doc);
    const seen = new Set(handles.map(handle => owners.get(handle)));
    for (const handle of rangeHandles) {
      const owner = owners.get(handle);
      if (seen.has(owner)) continue;
      seen.add(owner);
      handles.push(handle);
    }
    return handles;
  }

  const optionsFor = (doc, settings) => doc.indentation ? { tabSize: doc.indentation.tabSize, insertSpaces: doc.indentation.insertSpaces }
    : typeof settings?.tabSize === 'number' && typeof settings.insertSpaces === 'boolean'
    ? settings : { tabSize: options.tabSize, insertSpaces: options.insertSpaces };

  function provide(handle, doc, range, settings, selectionOnly = false, token = none) {
    const uri = URI.file(doc.path);
    const opts = optionsFor(doc, settings);
    if (documents.has(handle)) return features.$provideDocumentFormattingEdits(handle, uri, opts, token);
    if (selectionOnly && multiple.has(handle)) {
      return features.$provideDocumentRangesFormattingEdits(handle, uri, [range], opts, token);
    }
    const target = range ?? new EditPositions(doc.text).textLength.toRange();
    return features.$provideDocumentRangeFormattingEdits(handle, uri, target, opts, token);
  }

  // Formatters that take one range at a time can change the same text twice.
  // Join two such ranges and ask again until no edits overlap.
  async function provideRanges(handle, doc, targets, settings, token = none) {
    if (multiple.has(handle)) {
      return features.$provideDocumentRangesFormattingEdits(handle, URI.file(doc.path), targets, optionsFor(doc, settings), token);
    }
    const compute = async range => ({ range, edits: await provide(handle, doc, range, settings, true, token) ?? [] });
    const results = [];
    for (const target of targets) {
      let next = await compute(target);
      for (let i = 0; i < results.length;) {
        if (token.isCancellationRequested) return;
        if (!overlapping(results[i].edits, next.edits)) { i++; continue; }
        const [previous] = results.splice(i, 1);
        next = await compute(Range.plusRange(previous.range, next.range));
        i = 0;
      }
      results.push(next);
    }
    return results.flatMap(result => result.edits);
  }

  function current(doc) {
    const next = docs.get(doc.path);
    return next?.version === doc.version && next.languageId === doc.languageId && next.text === doc.text;
  }

  // `part` is true for the selection or 'modified' for changed lines.
  async function format(path = active(), part = false) {
    const selectionOnly = part === true, modified = part === 'modified';
    const doc = docs.get(path);
    if (!doc) throw new Error('Open a document to format it');
    const before = selectionOnly ? selection(doc) : undefined;
    function check() {
      if (!current(doc)) throw new Error('Document changed before formatting completed');
      if (before && (active() !== path || !before.equalsRange(selection(docs.get(path))))) {
        throw new Error('Selection changed before formatting completed');
      }
    }
    await activate('onLanguage:' + doc.languageId);
    check();
    const handles = ordered(doc, !!part);
    if (!handles.length) {
      if (!part) throw new Error('No formatter registered for ' + doc.languageId);
      return send({ type: 'message', level: 'info', text: 'No selection formatter registered for ' + doc.languageId });
    }
    let targets;
    if (modified) {
      const lines = await formatting.modifiedLines(doc, none);
      check();
      if (!lines?.length) {
        return send({ type: 'message', level: 'info', text: lines ? 'No modified lines to format.' : 'Source control has no earlier version of this file.' });
      }
      targets = changedRanges(doc, lines);
    }
    const settings = documentSettings(configuration, doc);
    let handle = handles[0];
    if (handles.length > 1) {
      const preferred = settings.getValue('editor.defaultFormatter');
      handle = handles.find(h => owners.get(h) === preferred?.toLowerCase?.());
      if (handle === undefined) {
        const items = handles.map((h, index) => ({
          handle: index, label: labels.get(h) || owners.get(h), description: owners.get(h),
        }));
        const { ok, value } = await request({
          type: 'pick', title: modified ? 'Format Modified Lines With…' : selectionOnly ? 'Format Selection With…' : 'Format Document With…',
          placeholder: 'Select a formatter', items,
        });
        if (!ok || !Number.isInteger(value) || !owners.has(handles[value])) return;
        handle = handles[value];
        check();
      }
    }
    const range = before?.isEmpty() ? currentLine(doc, before.startLineNumber) : before;
    const size = settings.getValue('editor.tabSize');
    const indentation = {
      tabSize: Number.isInteger(size) && size > 0 && size <= 256 ? size : options.tabSize,
      insertSpaces: settings.getValue('editor.insertSpaces') !== false,
    };
    const edits = modified ? await provideRanges(handle, doc, targets, indentation)
      : await provide(handle, doc, range, indentation, selectionOnly);
    if (!edits?.length || !owners.has(handle)) return;
    check();
    const mapped = before && mapSelection(docs.get(path), before, edits);
    if (!await edit(path, doc.version, edits, { selection: mapped })) {
      throw new Error('Document changed before formatting completed');
    }
  }

  // The formatter to use when nobody can be asked.
  function preferred(handles, settings) {
    const owner = settings.getValue('editor.defaultFormatter')?.toLowerCase?.();
    return owner ? handles.find(h => owners.get(h) === owner) : handles.length === 1 ? handles[0] : undefined;
  }

  // Any change since the paste makes its range useless.
  async function formatPasted({ path, version, range: { start, end } }) {
    const doc = docs.get(path);
    if (doc?.version !== version) return;
    await activate('onLanguage:' + doc.languageId);
    if (!current(doc)) return;
    const settings = documentSettings(configuration, doc);
    const handle = preferred(ordered(doc, true), settings);
    if (handle === undefined) return;
    const target = new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
    const edits = await provideRanges(handle, doc, [target], settings.getValue('editor'));
    if (!edits?.length || !owners.has(handle) || !current(doc)) return;
    const { anchor, activePosition } = docs.get(path);
    const before = [anchor ?? activePosition, activePosition ?? anchor];
    await edit(path, version, edits, before[0] && {
      selection: { before, after: trackSelection(doc.text, before, edits) },
    });
  }

  // Saving a background tab must never prompt or focus a formatter picker.
  async function onSave(doc, settings, token) {
    const mode = settings.getValue('editor.formatOnSaveMode');
    let targets;
    if (mode === 'modifications' || mode === 'modificationsIfAvailable') {
      const lines = await formatting.modifiedLines(doc, token);
      if (!lines ? mode === 'modifications' : !lines.length) return;
      if (lines) targets = changedRanges(doc, lines);
    }
    const handles = ordered(doc, !!targets);
    const handle = preferred(handles, settings);
    if (handle === undefined) {
      if (handles.length) send({ type: 'message', level: 'warning',
        text: 'Set editor.defaultFormatter to an available formatter for ' + doc.languageId + '.' });
      return;
    }
    const edits = targets ? await provideRanges(handle, doc, targets, settings.getValue('editor'), token)
      : await provide(handle, doc, undefined, settings.getValue('editor'), false, token);
    if (!edits?.length || !owners.has(handle)) return;
    if (!current(doc) || !await edit(doc.path, doc.version, edits)) {
      throw new Error('Document changed before formatting completed');
    }
  }

  // API queries return internal TextEdit DTOs for the upstream converter.
  // They can target a background file and never apply the proposed edits.
  async function execute(id, resource, rangeOrOptions, settings) {
    const doc = docs.get(URI.revive(resource).fsPath);
    if (!doc) return;
    const rangeOnly = id === rangeCommand;
    const range = rangeOnly ? Range.lift(rangeOrOptions) : undefined;
    if (rangeOnly && !range) throw new Error('A formatting range is required');
    await activate('onLanguage:' + doc.languageId);
    for (const handle of ordered(doc, rangeOnly)) {
      if (!current(doc)) return;
      if (!owners.has(handle)) continue;
      try {
        const edits = await provide(handle, doc, range, rangeOnly ? settings : rangeOrOptions);
        if (edits?.length && owners.has(handle) && current(doc)) return edits;
      } catch (error) {
        console.warn(error);
      }
    }
  }

  const formatting = {
    // Source control replaces this once it is ready.
    modifiedLines: async () => null,
    services, format, formatPasted, onSave, execute, api: new Set([documentCommand, rangeCommand]),
    unregister(handle) {
      documents.delete(handle);
      ranges.delete(handle);
      owners.delete(handle);
      labels.delete(handle);
      multiple.delete(handle);
    },
  };
  return formatting;
}
