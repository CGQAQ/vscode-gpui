import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { TextEdit, TextReplacement } from 'vs/editor/common/core/edits/textEdit.js';
import { Range } from 'vs/editor/common/core/range.js';
import { EditPositions } from './text-edits.mjs';
import { containingFolder } from './workspace.mjs';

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

export function createFormatting({ ext, docs, active, activate, providers, edit, options, send, request, configuration, folders }) {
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

  function provide(handle, doc, range, settings, selectionOnly = false, token = none) {
    const uri = URI.file(doc.path);
    const opts = doc.indentation ? { tabSize: doc.indentation.tabSize, insertSpaces: doc.indentation.insertSpaces }
      : typeof settings?.tabSize === 'number' && typeof settings.insertSpaces === 'boolean'
      ? settings : { tabSize: options.tabSize, insertSpaces: options.insertSpaces };
    if (documents.has(handle)) return features.$provideDocumentFormattingEdits(handle, uri, opts, token);
    if (selectionOnly && multiple.has(handle)) {
      return features.$provideDocumentRangesFormattingEdits(handle, uri, [range], opts, token);
    }
    const target = range ?? new EditPositions(doc.text).textLength.toRange();
    return features.$provideDocumentRangeFormattingEdits(handle, uri, target, opts, token);
  }

  function current(doc) {
    const next = docs.get(doc.path);
    return next?.version === doc.version && next.languageId === doc.languageId && next.text === doc.text;
  }

  async function format(path = active(), selectionOnly = false) {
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
    const handles = ordered(doc, selectionOnly);
    if (!handles.length) {
      if (!selectionOnly) throw new Error('No formatter registered for ' + doc.languageId);
      return send({ type: 'message', level: 'info', text: 'No selection formatter registered for ' + doc.languageId });
    }
    const { defaults, userLocal, workspace } = configuration;
    const folder = configuration.folders.length && containingFolder(folders, doc.path);
    const scoped = folder ? configuration.folders[folder.index][1] : undefined;
    const settings = defaults.merge(userLocal, workspace, ...(scoped ? [scoped] : [])).override(doc.languageId);
    let handle = handles[0];
    if (handles.length > 1) {
      const preferred = settings.getValue('editor.defaultFormatter');
      handle = handles.find(h => owners.get(h) === preferred?.toLowerCase?.());
      if (handle === undefined) {
        const items = handles.map((h, index) => ({
          handle: index, label: labels.get(h) || owners.get(h), description: owners.get(h),
        }));
        const { ok, value } = await request({
          type: 'pick', title: selectionOnly ? 'Format Selection With…' : 'Format Document With…',
          placeholder: 'Select a formatter', items,
        });
        if (!ok || !Number.isInteger(value) || !owners.has(handles[value])) return;
        handle = handles[value];
        check();
      }
    }
    const range = before?.isEmpty() ? currentLine(doc, before.startLineNumber) : before;
    const size = settings.getValue('editor.tabSize');
    const edits = await provide(handle, doc, range, {
      tabSize: Number.isInteger(size) && size > 0 && size <= 256 ? size : options.tabSize,
      insertSpaces: settings.getValue('editor.insertSpaces') !== false,
    }, selectionOnly);
    if (!edits?.length || !owners.has(handle)) return;
    check();
    const mapped = before && mapSelection(docs.get(path), before, edits);
    if (!await edit(path, doc.version, edits, { selection: mapped })) {
      throw new Error('Document changed before formatting completed');
    }
  }

  // Saving a background tab must never prompt or focus a formatter picker.
  async function onSave(doc, settings, token) {
    const handles = ordered(doc, false);
    const preferred = settings.getValue('editor.defaultFormatter')?.toLowerCase?.();
    const handle = preferred ? handles.find(h => owners.get(h) === preferred)
      : handles.length === 1 ? handles[0] : undefined;
    if (handle === undefined) {
      if (handles.length) send({ type: 'message', level: 'warning',
        text: 'Set editor.defaultFormatter to an available formatter for ' + doc.languageId + '.' });
      return;
    }
    const edits = await provide(handle, doc, undefined, settings.getValue('editor'), false, token);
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

  return {
    services, format, onSave, execute, api: new Set([documentCommand, rangeCommand]),
    unregister(handle) {
      documents.delete(handle);
      ranges.delete(handle);
      owners.delete(handle);
      labels.delete(handle);
      multiple.delete(handle);
    },
  };
}
