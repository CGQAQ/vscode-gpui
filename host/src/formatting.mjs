import { CancellationToken } from 'vs/base/common/cancellation.js';
import { Range } from 'vs/editor/common/core/range.js';
import { isDeepStrictEqual } from 'node:util';
import { EditPositions, withinText } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { createDefaultFormatter } from './default-formatter.mjs';
import { resourceOf } from './texts.mjs';
import { say } from './words.mjs';

const documentCommand = '_executeFormatDocumentProvider';
const rangeCommand = '_executeFormatRangeProvider';
const none = CancellationToken.None;
// Not an ID that an extension can register.
const configure = 'formatter/configure/dfl';
const conflict = Symbol(configure);

function selection(doc) {
  const anchor = doc.anchor ?? doc.activePosition ?? { line: 0, character: 0 };
  const caret = doc.activePosition ?? anchor;
  return new Range(anchor.line + 1, anchor.character + 1, caret.line + 1, caret.character + 1);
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

export function createFormatting({ ext, docs, active, activate, providers, edit, options, send, request, configuration,
  extensions, update, confirm, setFormatters, languageStatus }) {
  const features = ext.ExtHostLanguageFeatures;
  const documents = new Map();
  const ranges = new Map();
  const owners = new Map();
  const labels = new Map();
  const multiple = new Set();
  const defaults = createDefaultFormatter({ extensions, configuration, update, request, confirm });
  const describe = handle => ({ owner: owners.get(handle), label: labels.get(handle) });
  const services = {
    $registerDocumentFormattingSupport(handle, selector, extensionId, name) {
      documents.set(handle, selector);
      labels.set(handle, name);
      owners.set(handle, extensionId.value);
      refresh();
    },
    $registerRangeFormattingSupport(handle, selector, extensionId, name, supportsRanges) {
      ranges.set(handle, selector);
      labels.set(handle, name);
      owners.set(handle, extensionId.value);
      if (supportsRanges) multiple.add(handle);
      refresh();
    },
  };

  // Code - OSS offers range providers as whole-document formatters only
  // when their extension has no matching document formatter of its own.
  function ordered(doc, rangeOnly) {
    const rangeHandles = providers(ranges, doc);
    if (rangeOnly) return rangeHandles;
    const handles = providers(documents, doc);
    const owned = handle => owners.get(handle).toLowerCase();
    const seen = new Set(handles.map(owned));
    for (const handle of rangeHandles) {
      const owner = owned(handle);
      if (seen.has(owner)) continue;
      seen.add(owner);
      handles.push(handle);
    }
    return handles;
  }

  // Commands and their shortcuts depend on what can format the active file.
  let shown, waiting = false;
  function publish() {
    waiting = false;
    const doc = docs.get(active());
    const whole = doc ? providers(documents, doc).length : 0, part = doc ? providers(ranges, doc).length : 0;
    const next = { document: whole + part > 0, documents: whole + part > 1, selection: part > 0, selections: part > 1 };
    if (!isDeepStrictEqual(next, shown)) {
      shown = next;
      send({ type: 'formatters', ...next });
      setFormatters({
        editorHasDocumentFormattingProvider: next.document,
        editorHasMultipleDocumentFormattingProvider: next.documents,
        editorHasDocumentSelectionFormattingProvider: next.selection,
        editorHasMultipleDocumentSelectionFormattingProvider: next.selections,
      });
    }
    const handles = doc ? ordered(doc, false) : [];
    const { problem } = handles.length ? defaults.analyze(doc, handles.map(describe)) : {};
    if (problem) languageStatus.$setLanguageStatus(conflict, {
      id: 'formatter.conflict', name: say('Formatter Conflicts'), source: '', severity: 3, label: say('Formatting'), detail: problem,
      selector: [{ language: doc.languageId, pattern: resourceOf(doc.path).fsPath }],
      command: { id: configure, title: say('Configure...'), arguments: [doc.path] },
    });
    else languageStatus.$removeLanguageStatus(conflict);
  }
  function refresh() {
    if (waiting) return;
    waiting = true;
    queueMicrotask(publish);
  }

  const optionsFor = (doc, settings) => doc.indentation ? { tabSize: doc.indentation.tabSize, insertSpaces: doc.indentation.insertSpaces }
    : typeof settings?.tabSize === 'number' && typeof settings.insertSpaces === 'boolean'
    ? settings : { tabSize: options.tabSize, insertSpaces: options.insertSpaces };

  function query(handle, doc, range, settings, selectionOnly = false, token = none) {
    const uri = resourceOf(doc.path);
    const opts = optionsFor(doc, settings);
    if (documents.has(handle)) return features.$provideDocumentFormattingEdits(handle, uri, opts, token);
    if (selectionOnly && multiple.has(handle)) {
      return features.$provideDocumentRangesFormattingEdits(handle, uri, [range], opts, token);
    }
    const target = range ?? new EditPositions(doc.text).textLength.toRange();
    return features.$provideDocumentRangeFormattingEdits(handle, uri, target, opts, token);
  }
  const provide = async (handle, doc, ...rest) => withinText(doc.text, await query(handle, doc, ...rest));

  // Formatters that take one range at a time can change the same text twice.
  // Join two such ranges and ask again until no edits overlap.
  async function provideRanges(handle, doc, targets, settings, token = none) {
    if (multiple.has(handle)) {
      return withinText(doc.text,
        await features.$provideDocumentRangesFormattingEdits(handle, resourceOf(doc.path), targets, optionsFor(doc, settings), token));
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

  const formatted = (asked = false) => send({ type: 'signal', name: 'format', asked });

  // `part` is true for the selection or 'modified' for changed lines.
  // `how` can ask for the formatter with 'choose', name one with an extension
  // ID in `formatter`, or offer to install one with 'offer'.
  async function format(path = active(), part = false, how) {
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
      if (!part) return how === 'offer' ? offer(doc) : undefined;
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
    const formatters = handles.map(describe);
    const index = how?.formatter ? formatters.findIndex(item => item.owner.toLowerCase() === how.formatter.toLowerCase())
      : how === 'choose' ? await defaults.selectOnce(doc, formatters)
      : await defaults.select(doc, formatters, !!part);
    const handle = handles[index];
    if (!owners.has(handle)) return;
    check();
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
    const { anchor, activePosition } = docs.get(path);
    const caret = activePosition ?? anchor ?? { line: 0, character: 0 };
    if (!await edit(path, doc.version, edits, { format: 'reveal', selection: before && { before: [anchor ?? caret, caret] } })) {
      throw new Error('Document changed before formatting completed');
    }
    formatted(true);
  }

  async function offer(doc) {
    const buttons = [{ handle: 0, title: say('&&Install Formatter...') }];
    const text = say`There is no formatter for '${doc.languageId}' files installed.`;
    if (await confirm('info', text, undefined, buttons) !== 0) return;
    send({ type: 'searchExtensions', query: 'category:formatters ' + doc.languageId });
  }

  // Several texts of a notebook change together, so the caller applies the
  // edits. Only a command can ask which formatter to use. Returns nothing if
  // there is none.
  async function choose(doc, asks) {
    const handles = ordered(doc, false), formatters = handles.map(describe);
    if (!handles.length) return;
    const { index, problem } = asks ? { index: await defaults.select(doc, formatters) } : defaults.analyze(doc, formatters);
    return { handle: handles[index], problem };
  }

  async function setDefault(path) {
    const doc = docs.get(path);
    const handles = doc ? ordered(doc, false) : [];
    if (handles.length) await defaults.choose(doc, handles.map(describe));
  }

  // Any change since the paste makes its range useless.
  async function formatPasted({ path, version, range: { start, end } }) {
    const doc = docs.get(path);
    if (doc?.version !== version) return;
    await activate('onLanguage:' + doc.languageId);
    if (!current(doc)) return;
    const settings = documentSettings(configuration, doc);
    const handles = ordered(doc, true);
    const { index } = handles.length ? defaults.analyze(doc, handles.map(describe), true) : {};
    if (index === undefined) return;
    const handle = handles[index];
    const target = new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1);
    const edits = await provideRanges(handle, doc, [target], settings.getValue('editor'));
    if (!edits?.length || !owners.has(handle) || !current(doc)) return;
    const { anchor, activePosition } = docs.get(path);
    const before = [anchor ?? activePosition, activePosition ?? anchor];
    if (await edit(path, version, edits, { format: 'reveal', selection: before[0] && { before } })) formatted();
  }

  // Saving a background tab must never prompt or focus a formatter picker.
  async function onSave(doc, settings, token, tell) {
    const mode = settings.getValue('editor.formatOnSaveMode');
    let targets;
    if (mode === 'modifications' || mode === 'modificationsIfAvailable') {
      const lines = await formatting.modifiedLines(doc, token);
      if (!lines ? mode === 'modifications' : !lines.length) return;
      if (lines) targets = changedRanges(doc, lines);
    }
    const handles = ordered(doc, !!targets);
    if (!handles.length) return;
    const { index, problem } = defaults.analyze(doc, handles.map(describe), !!targets);
    if (problem) return void send({ type: 'message', level: 'info', text: problem });
    const handle = handles[index];
    tell(labels.get(handle) || owners.get(handle));
    const edits = targets ? await provideRanges(handle, doc, targets, settings.getValue('editor'), token)
      : await provide(handle, doc, undefined, settings.getValue('editor'), false, token);
    if (!edits?.length || !owners.has(handle)) return;
    if (!current(doc) || !await edit(doc.path, doc.version, edits, { format: targets ? 'reveal' : 'keep' })) {
      throw new Error('Document changed before formatting completed');
    }
    formatted();
  }

  // API queries return internal TextEdit DTOs for the upstream converter.
  // They can target a background file and never apply the proposed edits.
  async function execute(id, resource, rangeOrOptions, settings) {
    const doc = docs.at(resource);
    if (!doc) return;
    const rangeOnly = id === rangeCommand;
    const range = rangeOnly ? Range.lift(rangeOrOptions) : undefined;
    if (rangeOnly && !range) throw new Error('A formatting range is required');
    await activate('onLanguage:' + doc.languageId);
    for (const handle of ordered(doc, rangeOnly)) {
      if (!current(doc)) return;
      if (!owners.has(handle)) continue;
      try {
        const edits = await query(handle, doc, range, rangeOnly ? settings : rangeOrOptions);
        if (edits?.length && owners.has(handle) && current(doc)) return edits;
      } catch (error) {
        console.warn(error);
      }
    }
  }

  const formatting = {
    // Source control replaces this once it is ready.
    modifiedLines: async () => null,
    services, refresh, format, setDefault, formatPasted, onSave, execute, choose,
    whole: (handle, doc, token) => provide(handle, doc, undefined, undefined, false, token),
    api: new Set([documentCommand, rangeCommand]),
    unregister(handle) {
      documents.delete(handle);
      ranges.delete(handle);
      owners.delete(handle);
      labels.delete(handle);
      multiple.delete(handle);
      refresh();
    },
  };
  return formatting;
}
