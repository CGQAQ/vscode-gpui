import { raceTimeout } from 'vs/base/common/async.js';
import { applyResources, confirmEdits, joinOperation, prepareExplorer } from './resource-edits.mjs';
import { createFileEdits } from './file-edits.mjs';
import { createMixedEdits, isMixed } from './mixed-edits.mjs';
import { createFileService } from './file-service.mjs';
import { createDocumentLinks } from './document-links.mjs';
import { createTransferEdits } from './transfer-edits.mjs';
import { createRefactorPreview, wantsReview } from './refactor-preview.mjs';
import { contributedMode } from './modes.mjs';
import { containingFolder } from './workspace.mjs';
import { readFile, stat } from 'node:fs/promises';
import { createFormatting } from './formatting.mjs';
import { participantProgress } from './participant-progress.mjs';
import { createSavePipeline, saveActions } from './save.mjs';
import { documentSettings } from './settings.mjs';
import { createLanguage } from './language.mjs';
import { createVirtualDocuments } from './virtual-documents.mjs';
import { createCellTexts, isCell } from './cell-texts.mjs';
import { createTexts, fileUri, isAnyFile, isFile, isUntitled, keyOf, rank, resourceOf } from './texts.mjs';
import { farFile, isThere } from './remote/authorities.mjs';
import { createDiffDocuments } from './diff-documents.mjs';
import { createQuietDocuments } from './quiet-documents.mjs';
import { createDecorations } from './decorations.mjs';
import { createMergeTexts } from './merge-texts.mjs';
import { createMoreEditors } from './more-editors.mjs';
import { EditPositions } from './text-edits.mjs';
import { describedChanges, trackedSpans } from './tracked-edits.mjs';
import { createEditOrder, editSequences, singleTextResource } from './edit-sequence.mjs';
import { fileEncodings } from './file-encodings.mjs';
import { decodeText, matchesEncoding, mostText, openEncoding } from './text-encoding.mjs';
import { createWorkspaceSymbols } from './workspace-symbols.mjs';
import { createDocumentHighlights } from './document-highlights.mjs';
import { createDocumentColors } from './document-colors.mjs';
import { createGrammars } from './textmate.mjs';
import { createSemanticTokens } from './semantic-tokens.mjs';
import { createUnpairedBrackets } from './unpaired-brackets.mjs';
import { createTokenInspector } from './inspect.mjs';
import { createSyntaxTokens } from './syntax-tokens.mjs';
import { createFolding } from './folding.mjs';
import { createCodeLenses } from './code-lenses.mjs';
import { createInlayHints } from './inlay-hints.mjs';
import { createSelectionRanges } from './selection-ranges.mjs';
import { createDocumentSymbols } from './document-symbols.mjs';
import { createSignatures } from './signatures.mjs';
import { createOffers } from './offers.mjs';
import { createInlineCompletions } from './inline-completions.mjs';
import { createCompletions } from './completions.mjs';
import { absoluteTabstops, asWritten, expandFragments, expandSnippet } from './snippets.mjs';
import { createSnippetCommands } from './snippet-commands.mjs';
import { tabResource, targetColumn } from './tabs.mjs';
import { URI } from 'vs/base/common/uri.js';
import { TextEditorSelectionSource } from 'vs/platform/editor/common/editor.js';
import { PositionOffsetTransformer } from 'vs/editor/common/core/text/positionToOffset.js';
import { Range } from 'vs/editor/common/core/range.js';

const start = { line: 0, character: 0 };
// Code OSS converts the editor's programmatic source to SelectionChangeKind.Command.
// Unknown or unreported sources leave the extension event's kind undefined.
const selectionSources = new Map([
  ['keyboard', 'keyboard'], ['mouse', 'mouse'], ['command', TextEditorSelectionSource.PROGRAMMATIC],
]);
const options = {
  tabSize: 4, indentSize: 4, originalIndentSize: 'tabSize', insertSpaces: true, cursorStyle: 1, lineNumbers: 1,
};
// Code - OSS RenderLineNumbersType: Off, On, Relative, Interval.
function lineNumberStyle(value, previous = options.lineNumbers) {
  return Number.isInteger(value) && value >= 0 && value <= 3 ? value : previous;
}
// VS Code TextEditorCursorStyle: Line, Block, Underline and their thin or outlined forms.
function cursorStyle(value, previous = options.cursorStyle) {
  return Number.isInteger(value) && value >= 1 && value <= 6 ? value : previous;
}
function editorOptions({ indentation: style, lineNumbers = options.lineNumbers, cursorStyle = options.cursorStyle }) {
  if (!style) return { ...options, lineNumbers, cursorStyle };
  return { ...options, lineNumbers, cursorStyle, tabSize: style.tabSize, insertSpaces: style.insertSpaces,
    indentSize: style.indentSize ?? style.tabSize, originalIndentSize: style.indentSize ?? 'tabSize' };
}

const eol = crlf => crlf ? '\r\n' : '\n';

function addDocument(doc, isReadonly = !!doc.readonly) {
  return {
    uri: resourceOf(doc.path), versionId: doc.version, lines: doc.text.split(/\r\n|\r|\n/), EOL: eol(doc.crlf),
    languageId: doc.languageId, isDirty: doc.dirty, encoding: doc.encoding, isReadonly,
  };
}

// Comparisons keep the original wire text for viewport validation. The Code
// OSS document mirror joins its lines with one EOL, so compute change offsets
// against that representation even for mixed or bare-CR comparison sources.
function mirrorText(doc) {
  if (doc.uri?.scheme !== 'file') return doc.text;
  return doc.crlf ? doc.text.replace(/\r(?!\n)|(?<!\r)\n/g, '\r\n') : doc.text.replace(/\r/g, '\n');
}

// Code OSS reports setEOL as a full model replacement, even when the
// document contains just one line and the serialized text is identical.
function modelChanges(prev, next, spans) {
  const before = mirrorText(prev);
  const after = mirrorText(next);
  if (prev.crlf === next.crlf) return describedChanges(before, after, spans) ?? [change(before, after)];
  const positions = new PositionOffsetTransformer(before);
  return [{
    range: Range.fromPositions(positions.getPosition(0), positions.getPosition(before.length)),
    rangeOffset: 0, rangeLength: before.length, text: after,
  }];
}

/** Whether the window has such files itself. All others belong to an extension. */
const isReal = uri => uri?.scheme === 'file' || isThere(uri);

export function filePath(resource) {
  const uri = URI.revive(resource);
  if (uri?.scheme !== 'file') throw new Error('Only local files are supported');
  return uri.fsPath;
}

function selection({ anchor = start, activePosition = anchor }) {
  return {
    selectionStartLineNumber: anchor.line + 1, selectionStartColumn: anchor.character + 1,
    positionLineNumber: activePosition.line + 1, positionColumn: activePosition.character + 1,
  };
}

function selections(doc) {
  return [selection(doc), ...(doc.secondary ?? []).map(([anchor, activePosition]) => selection({ anchor, activePosition }))];
}

function cursor({ anchor, activePosition, secondary }) {
  return { anchor, activePosition, secondary };
}

function sameSelections(a, b) {
  return a.length === b.length && a.every((item, i) => Object.keys(item).every(k => item[k] === b[i][k]));
}

function sameRanges(previous, ranges) {
  return previous.length === ranges.length && previous.every((r, i) => {
    const next = ranges[i];
    return next?.start?.line === r.startLineNumber - 1 && next?.start?.character === r.startColumn - 1
      && next?.end?.line === r.endLineNumber - 1 && next?.end?.character === r.endColumn - 1;
  });
}

// Scroll events share one UTF-16 line index across all panes of a snapshot.
// Unlike local snapshots, provider documents can change their version in place.
const viewportPositions = new WeakMap();
function measuredRanges(doc, snapshot, diff) {
  if (diff ? diff.diffVersion !== snapshot.version : snapshot.version !== doc.version || snapshot.model !== doc.model) return;
  if (!snapshot.ranges.length) return [];
  let index = viewportPositions.get(doc);
  if (index?.version !== doc.version) {
    index = { version: doc.version, positions: new EditPositions(doc.text.replace(/\r(?!\n)/g, '\n')) };
    viewportPositions.set(doc, index);
  }
  const ranges = [];
  let last = -1;
  try {
    for (const { start, end } of snapshot.ranges) {
      if (![start.line, start.character, end.line, end.character].every(Number.isSafeInteger)) return;
      const first = index.positions.offset(start.line + 1, start.character + 1);
      const next = index.positions.offset(end.line + 1, end.character + 1);
      if (first < last || next < first) return;
      ranges.push(new Range(start.line + 1, start.character + 1, end.line + 1, end.character + 1));
      last = next;
    }
  } catch {
    // A partial viewport would incorrectly expose hidden or folded text.
    return;
  }
  return ranges;
}

function endpoints(s) {
  return [
    { line: s.selectionStartLineNumber - 1, character: s.selectionStartColumn - 1 },
    { line: s.positionLineNumber - 1, character: s.positionColumn - 1 },
  ];
}

// Both APIs use UTF-16. Keep CRLF and surrogate pairs intact when deriving
// the changed span from two full snapshots.
export function change(before, after) {
  let left = 0;
  let right = 0;
  const n = Math.min(before.length, after.length);
  while (left < n && before[left] === after[left]) left++;
  if (left && /[\r\uD800-\uDBFF]/.test(before[left - 1])) left--;
  while (right < n - left && before.at(-right - 1) === after.at(-right - 1)) right++;
  if (right && /[\n\uDC00-\uDFFF]/.test(before.at(-right))) right--;
  const positions = new PositionOffsetTransformer(before);
  return {
    range: Range.fromPositions(positions.getPosition(left), positions.getPosition(before.length - right)),
    rangeOffset: left, rangeLength: before.length - left - right,
    text: after.slice(left, after.length - right),
  };
}

function composeEdits(source, edits, endOfLine, path, snippetContext, currentCrlf, tracking) {
  const positions = new EditPositions(source);
  let size = 0, stops = [], deadline;
  const replacements = edits.map(({ range, text, eol, template, insertAsSnippet, keepWhitespace, reversed, forceMoveMarkers }, cursorIndex) => {
    // TextEditorEdit.delete sends null and an end-of-line edit has no text.
    let fields;
    text ??= '';
    if (eol !== undefined) endOfLine = eol;
    const [start, end] = positions.span(range);
    if (end < start) throw new Error('Invalid extension edit range');
    if (template !== undefined) {
      const context = snippetContext(positions, path, start, end, reversed ? start : end);
      if (keepWhitespace) Object.assign(context, asWritten);
      context.cursorIndex = cursorIndex;
      // A multi-cursor insertion shares one deadline across its transforms.
      deadline ??= performance.now() + 100;
      context.deadline = deadline;
      const snippet = expandSnippet(template, context);
      text = snippet.text;
      fields = snippet.tabstops;
    }
    if (typeof text !== 'string' || !text.isWellFormed() || text.includes('\0')) throw new Error('Invalid extension text');
    size += Buffer.byteLength(text);
    if (size > mostText) throw new Error('Extension edits are too large');
    return { start, end, text, fields, insertAsSnippet, keepWhitespace, forceMoveMarkers, cursorIndex };
  });
  replacements.sort((a, b) => a.start - b.start || a.end - b.end);
  let cursor = 0, length = 0;
  const chunks = [];
  const fragments = [];
  const add = text => {
    chunks.push(text);
    length += text.replace(/\r\n/g, '\n').length;
  };
  for (const { start, end, text, fields, insertAsSnippet, keepWhitespace, cursorIndex } of replacements) {
    if (start < cursor) throw new Error('Overlapping extension edits');
    add(source.slice(cursor, start));
    // The cursors go through the fields of all of them together.
    if (fields) stops.push(...fields.map(({ start, end, ...stop }) =>
      ({ ...stop, start: length + start, end: length + end, ...cursorIndex && { cursor: cursorIndex } })));
    if (insertAsSnippet) {
      const context = snippetContext(positions, path, start, end);
      if (keepWhitespace) Object.assign(context, asWritten);
      context.cursorIndex = cursorIndex;
      fragments.push({ template: text, context, before: chunks.join('') });
      chunks.length = 0;
    } else {
      add(text);
    }
    cursor = end;
  }
  if (fragments.length) {
    // The literal prefix already includes earlier edits, so these stops
    // are absolute in the normalized result, including CRLF conversions.
    const snippet = expandFragments(fragments);
    chunks.unshift(snippet.text);
    stops = snippet.tabstops;
  }
  chunks.push(source.slice(cursor));
  // Do not infer a conversion from inserted text. A missing value means
  // keep this model's EOL, even after all line breaks were removed.
  const crlf = endOfLine === undefined ? undefined : endOfLine === 1;
  const newline = eol(crlf ?? currentCrlf ?? source.includes('\r\n'));
  const text = chunks.join('').replace(/\r\n|\r|\n/g, newline);
  if (Buffer.byteLength(text) > mostText) throw new Error('Extension result is too large');
  const tabstops = stops?.length ? stops : undefined;
  return { text, tabstops, crlf, spans: fragments.length ? undefined : trackedSpans(source, replacements, tracking) };
}

export function createDocuments({ comments, lookup, languageStatus, applyNotebookEdits, cellDocument, shownCells, openCell, saveNotebook, setCellLanguage, closeTab, workspace, ext, request, send, languages, extensions, activate, report, execute, snippetFiles, configuration, saveAsPrompt, openLink, labels,
  confirm, openList, setFormatters, updateSetting, fileChoice, trusted, encodingOf, schemaText, seenFolders, snippetPlaces }) {
  const { folders } = workspace;
  const docs = new Map();
  // The last versions of files whose tabs closed. A number never comes twice.
  const newest = new Map();
  const quiet = createQuietDocuments({
    tell: (path, version) => send({ type: 'textHeld', path, version }), newest: path => newest.get(path) ?? 0,
    known: path => docs.has(path) || !!diffDocuments.get(path), shown: path => more.shows(path), add: addDocument, update: updateDocument, language: activateLanguage, encodingAt: path => encodingAt(path), usualCrlf: (path, languageId) => usualCrlf(path, languageId),
    announce: delta => ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta(delta),
    inWorkspace: path => !!containingFolder(folders, path), log: error => console.error(error), far: path => farFile(path, disk.files),
  });
  const provided = key => {
    const doc = virtual.get(key);
    return doc?.expired ? undefined : doc;
  };
  const diffDocuments = createDiffDocuments({ docs, quiet, provided, add: addDocument, update: updateDocument, send });
  const snippetContext = (positions, path, ...offsets) => {
    const { languageId, indentation } = texts.get(path) ?? {}, context = positions.snippetContext(path, ...offsets);
    const currentWord = lookup.word(languageId, context.currentLine, context.column)?.word;
    return { ...context, currentWord, ...snippetPlaces(), languageId, indentation, comments: comments.get(languageId) };
  };
  const editTransaction = (source, edits, eol, path, currentCrlf, tracking) =>
    composeEdits(source, edits, eol, path, snippetContext, currentCrlf, tracking);
  const activating = new Set();
  const disk = createFileService({ ext, activate, request, trusted,
    moved: (from, to) => send({ type: 'movedThere', path: from.toString(), newPath: to.toString() }) });
  const virtual = createVirtualDocuments({ ext, activate, change, modelChanges, send, request, disk, labels, encodingOf, schemaText,
    joinSave: event => saves.join(event),
    configuration, languages, activateLanguage, saveAsPrompt, compared: diffDocuments,
    activeLanguage: () => texts.get(editorKey(active))?.languageId, invalidate() {
      diffDocuments.refresh();
      apiQueries.invalidate();
    } });
  // Tabs of extensions' documents are called `virtual:` and the URI, which
  // is also the key of the document.
  const editorKey = id => id?.startsWith('virtual:') ? id.slice(8) : id;
  const virtualEditor = id => id ? virtual.get(editorKey(id)) : undefined;
  /** The text with the cursor, also that of a cell. */
  const enteredText = () => docs.get(active) ?? virtualEditor(active);
  const activeDocument = () => isCell(active) ? undefined : enteredText();
  const mergeText = createMergeTexts({ has: id => more.has(id), get: id => more.get(id), ids: () => more.ids(), document: id => more.document(id), target: id => more.target(id) });
  const texts = createTexts(docs, virtual, key => diffDocuments.side(key) ?? mergeText(key));
  const diffId = (tabId, modified) => 'diff:' + JSON.stringify([tabId, modified]);
  const cells = createCellTexts({ docs, added: known, changed(last, next) {
    completions.changed(next.path, () => modelChanges(last, next));
    if (last.languageId !== next.languageId && next.path === active) languageStatus.select(next);
  } });
  // Providers and workspace edits address models by path. Editor RPCs address
  // a particular view of that model, even when several panes show one file.
  let active = null;
  let activeEditor = null;
  // What extensions were told. The keyboard can be in an editor that is none
  // of a tab, while commands still work with the one in the tab.
  let announced = null;
  const fileViews = new Map();
  const virtualTabs = new Map();
  let diffViews = new Map();
  /** The comparisons whose modified text is in an editor, by that editor. */
  const editable = new Map();
  const editorTabId = id => fileViews.get(id)?.tabId ?? virtualTabs.get(id) ?? diffViews.get(id)?.id;
  const comparisonOf = id => diffViews.get(id) ?? diffViews.get(editable.get(id));
  const viewports = new Map();
  /** Where the cursors in editors without a document of their own were. */
  const cursors = new Map();
  const pendingViewports = new WeakMap();
  let layout;
  let legacyTextTab;
  let visible = new Map();
  const more = createMoreEditors({
    quiet, compared: diffDocuments, modifiedId: diffId, moved: editorMoved,
    find: key => docs.get(key) ?? provided(key) ?? diffDocuments.get(key) ?? quiet.get(key),
    async focus(delta) {
      if (!layout) return;
      await focus(activeEditor, delta);
      const languageIds = more.ids().map(id => more.document(id)?.languageId).filter(Boolean);
      for (const id of new Set(languageIds)) await known(id);
    },
  });
  const decorations = createDecorations({ docs: texts, send,
    target: id => moreTarget(id) ?? fileTarget(id) ?? textTarget(id) ?? comparisonTarget(id) });
  const formatting = createFormatting({
    ext, docs: texts, active: () => editorKey(active), activate, providers, edit, options, send, request, configuration,
    extensions, update: updateSetting, confirm, setFormatters, languageStatus: languageStatus.service,
  });
  const workspaceSymbols = createWorkspaceSymbols({ ext, activate, send, folders });
  // Providers can also be asked about files that no editor shows.
  const readable = { ...texts, get: key => texts.get(key) ?? quiet.get(key), has: key => !!readable.get(key),
    at: uri => uri?.scheme && readable.get(keyOf(URI.revive(uri))) };
  async function readDocument(resource) {
    const uri = URI.revive(resource);
    if (!isReal(uri)) return open(uri);
    const path = keyOf(uri);
    await quiet.open(path);
    return path;
  }
  const context = { ext, docs: readable, active: () => editorKey(active), activate, providers, send, configuration };
  const documentSymbols = createDocumentSymbols(context);
  const selectionRanges = createSelectionRanges(context);
  const documentColors = createDocumentColors({ ...context, configuration });
  const grammars = createGrammars(extensions);
  const semanticTokens = createSemanticTokens({ ...context, configuration, grammars });
  const { scopes: syntaxScopes, kinds: tokenKinds, renew: renewLanguages, ...syntaxTokens } = createSyntaxTokens({
    request, languages, extensions, grammars, configuration,
    model(uri) {
      if (uri.scheme !== 'file') return texts.get(keyOf(uri)) ?? cellDocument?.(uri);
      if (uri.query || uri.fragment || URI.file(uri.fsPath).toString() !== uri.toString()) return;
      return docs.get(uri.fsPath) ?? diffDocuments.get(uri.fsPath);
    },
  });
  const inspectTokens = createTokenInspector({ docs: texts, grammars, semanticTokens, send });
  const unpairedBrackets = createUnpairedBrackets({ ...context, configuration, grammars });
  const folding = createFolding(context);
  const codeLenses = createCodeLenses({ ...context, configuration, execute });
  const inlayHints = createInlayHints({ ...context, configuration, execute, edit });
  const documentLinks = createDocumentLinks({ ...context, execute, virtual, openLink });
  const documentHighlights = createDocumentHighlights({ ...context, configuration });
  const signatures = createSignatures(context);
  const inline = createInlineCompletions({
    ...context, snippetContext, configuration, request, execute, read: readDocument, show: uri => open(uri, true),
    grammars, rename: { allows: (...args) => foundNames.allows(...args), apply: (...args) => foundNames.apply(...args) },
  });
  const completions = createCompletions({
    ...context, request, execute, snippetFiles, snippetContext, configuration, lookup, usesInline: inline.serves,
    applyEdits: (path, version, edits) => edit(path, version, edits),
  });
  const background = {
    folding, codeLenses,
    semanticTokens,
    documentColors,
    completion: completions, signature: signatures, documentSymbols, selectionRanges, inlayHints, documentHighlights, documentLinks,
  };
  const queries = [...Object.values(background), inline, unpairedBrackets];
  function invalidateQueries() {
    diffDocuments.refresh();
    invalidateLookup();
    for (const query of queries) query.invalidate();
  }

  const fileId = (path, tabId) => JSON.stringify([tabId, path]);
  function fileView(path, tabId, targeted = false) {
    // Save As can reuse a tab for a new model. Never rebind a live
    // TextEditor to a different TextDocument, even if its column is unchanged.
    const id = fileId(path, tabId);
    let view = fileViews.get(id);
    if (!view) {
      view = { path, tabId };
      fileViews.set(id, view);
    }
    if (targeted) view.targeted = true;
    return id;
  }

  function fileTarget(id) {
    if (!visible.has(id)) return;
    const view = fileViews.get(id);
    const path = view?.path ?? id;
    if (!docs.has(path)) return;
    // Older document snapshots and open replies did not carry a tab ID.
    // Preserve path-only addressing unless it would be ambiguous.
    const known = view?.targeted || layout?.paths.get(path)?.shared || isCell(path);
    return { path, tabId: known ? view?.tabId : undefined };
  }

  function textTarget(id) {
    const doc = visible.has(id) && !id.startsWith('diff:') && virtualEditor(id);
    return doc ? { path: keyOf(doc.uri) } : undefined;
  }

  /** The modified side of a comparison. Its version is the one of the comparison. */
  function comparisonTarget(id) {
    const diff = visible.has(id) && diffViews.get(id);
    return diff?.diffVersion == null ? undefined : { path: diff.modified, tabId: diff.id, compared: diff.diffVersion };
  }

  function moreTarget(id) {
    if (!visible.has(id) || !more.has(id)) return;
    // The window can still show an earlier text of a file.
    const { version } = more.target(id), size = more.get(id).text === undefined ? more.length(id) : undefined;
    return { path: id, compared: version, size };
  }

  /** An open file in an editor that is none of a tab, such as the other half of a split one. */
  function openTarget(id) {
    const doc = visible.has(id) && more.document(id);
    return doc && docs.get(doc.path) === doc ? { path: doc.path } : undefined;
  }

  /** A text that is in no tab, with the version that the window knows. */
  function seenText(id) {
    const doc = more.has(id) ? more.document(id) : undefined;
    if (!doc) return;
    const { text, model, languageId, notebook } = doc;
    return { path: id, uri: more.get(id).uri, version: more.target(id).version, text, model, languageId, notebook };
  }

  function editorDocument(id) {
    if (more.has(id)) return more.document(id);
    if (!id.startsWith('diff:')) return virtualEditor(id) ?? docs.get(fileViews.get(id)?.path ?? id);
    const diff = diffViews.get(id);
    if (!diff) return;
    if (diff.uri.scheme !== 'file') {
      return docs.get(diff.modified) ?? virtual.get(diff.modified) ?? diffDocuments.get(diff.sides?.[1]?.path);
    }
    if (diff.uri.authority || diff.uri.query || diff.uri.fragment) return;
    // A local comparison can display a file that already has a live model.
    // Reuse its URI without giving the read-only editor a writable file ID.
    return docs.get(diff.uri.fsPath) ?? (diff.snapshot && diffDocuments.get(diff.uri.fsPath));
  }

  const originalOf = view => `more:${view.id} old`;

  /** The side with this text in the comparison in front, or in the file of a list that has the cursor. */
  function comparedEditor(uri) {
    const view = comparisonOf(activeEditor), address = uri.toString();
    const has = doc => doc && (doc.uri ?? resourceOf(doc.path)).toString() === address;
    const others = view ? [originalOf(view)] : more.chosen();
    return (others.length ? [activeEditor, ...others] : others).find(id => visible.has(id) && has(editorDocument(id)));
  }

  /** The texts that tabs show, the active one first. A comparison has two, and a list of them more. */
  function shownDocuments() {
    const active = activeDocument();
    const shown = new Set(active ? [active] : []);
    for (const id of visible.keys()) {
      const doc = more.has(id) && !more.get(id).side ? undefined : editorDocument(id);
      if (doc && !isCell(doc.path)) shown.add(doc);
    }
    return [...shown];
  }

  // Native layout and document snapshots can arrive in either order. Keep
  // desired positions even if the corresponding document has not arrived yet.
  async function focus(editor, delta = {}) {
    const positions = layout ? new Map(layout.positions) : editor ? [[editor, 0]] : [];
    // Each cell on the screen is a text editor too, in no column.
    for (const { id, notebookId, view = notebookId } of layout?.notebooks ?? []) {
      for (const path of shownCells(view)) if (docs.has(path)) positions.set(fileView(path, id), undefined);
    }
    if (layout) for (const id of more.ids()) positions.set(id, undefined);
    const selected = layout ? layout.selected : editor;
    const next = new Map();
    const moved = Object.create(null);
    const removedKeys = delta.removedDocuments && new Set(delta.removedDocuments.map(keyOf));
    for (const [id, editorPosition] of positions) {
      const doc = editorDocument(id);
      if (!doc) continue;
      next.set(id, editorPosition);
      const view = fileViews.get(id);
      const diff = diffViews.get(id);
      const tabId = editorTabId(id);
      // A TextEditor is bound to one document instance. When restoring
      // a comparison after closing its live file, replace both atomically.
      const extra = more.get(id);
      const rebind = (diff || extra) && removedKeys?.has(keyOf(doc.uri ?? resourceOf(doc.path)));
      const replaced = visible.has(id) && (rebind || viewports.get(id)?.tabId !== tabId);
      if (replaced) {
        (delta.removedEditors ??= []).push(id);
        if (announced === id) delta.newActiveEditor = id;
      }
      if (!visible.has(id) || replaced) {
        if (view) {
          view.cursor ??= cursor(doc);
          view.modelClosed = false;
        }
        const target = view ?? diff ?? virtualEditor(id);
        const pending = pendingViewports.get(target);
        pendingViewports.delete(target);
        // Live panes start empty until layout has measured them. Legacy
        // path-only and unversioned diff editors do not publish measurements.
        const cached = rebind && viewports.get(id)?.ranges;
        const measured = extra ? measuredRanges(doc, { ...doc, ranges: extra.ranges })
          : pending && pending.tabId === tabId && measuredRanges(diff?.snapshot ?? doc, pending, diff);
        const live = extra ? true : view ? view.targeted || layout?.paths.get(doc.path)?.shared : diff ? diff.diffVersion != null : tabId;
        const ranges = measured || cached || (live ? [] : [new PositionOffsetTransformer(doc.text).textLength.toRange()]);
        viewports.set(id, { tabId, ranges });
        (delta.addedEditors ??= []).push({
          id, documentUri: doc.uri ?? resourceOf(doc.path), options: editorOptions({ ...doc, ...extra?.lineNumbers !== undefined && { lineNumbers: extra.lineNumbers } }),
          editorPosition, selections: selections(view?.cursor ?? more.cursor(id) ?? doc), visibleRanges: ranges,
        });
        cursors.set(id, more.cursor(id));
      } else if (visible.get(id) !== editorPosition) moved[id] = editorPosition;
    }
    for (const id of visible.keys()) {
      if (next.has(id)) continue;
      viewports.delete(id);
      cursors.delete(id);
      decorations.clear(id);
      (delta.removedEditors ??= []).push(id);
    }
    visible = next;
    const focused = activeEditor = next.has(selected) ? selected : null;
    const front = next.has(more.front()) ? more.front() : focused;
    if (front !== announced) delta.newActiveEditor = announced = front;
    const view = fileViews.get(focused);
    const left = active;
    active = view?.path ?? focused;
    if (left !== active) saves.focusLost(left);
    if (view) Object.assign(docs.get(active), view.cursor, { tabId: fileTarget(focused).tabId });
    languageStatus.select(focused && editorDocument(focused));
    formatting.refresh();
    invalidateQueries();
    if (Object.keys(moved).length) await ext.ExtHostEditors.$acceptEditorPositionData(moved);
    if (Object.keys(delta).length) await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta(delta);
  }

  async function syncEditors({ tabs, groups, active: index }) {
    virtual.syncDraftNames(tabs);
    // Before group snapshots, local editor IDs were paths. Only the selected
    // text tab can be addressed safely by the legacy TextEditor.hide API.
    legacyTextTab = !groups && tabs[index]?.kind === 'text' ? tabs[index] : undefined;
    const retained = new Set();
    const paths = new Map();
    const comparisons = new Map();
    virtualTabs.clear();
    editable.clear();
    const editorOf = (path, tabId) => {
      const other = paths.get(path);
      const id = fileView(path, tabId);
      if (other) other.shared = true;
      else paths.set(path, { id });
      retained.add(id);
      return id;
    };
    const editors = tabs.map(tab => {
      if (tab.kind === 'virtual') {
        const id = 'virtual:' + tab.uri;
        virtualTabs.set(id, tab.id);
        return id;
      }
      if (tab.kind === 'diff') {
        // Comparisons against different originals can share a modified URI.
        // A snapshot refresh changes the generation, not the editor identity.
        const id = diffId(tab.id, tab.modified);
        const previous = diffViews.get(id);
        const diffVersion = Number.isSafeInteger(tab.diffVersion) && tab.diffVersion >= 0 ? tab.diffVersion : undefined;
        const view = previous && previous.diffVersion === diffVersion && previous.original === tab.original
          ? previous : { id: tab.id, original: tab.original, modified: tab.modified, uri: tabResource(tab), diffVersion };
        view.editable = !!groups && !!tab.view;
        view.typed = tab.typesOriginal ? 0 : 1;
        comparisons.set(id, view);
        if (!view.editable) return id;
        const text = tab.inside?.find(({ id }) => id === tab.view);
        if (text) {
          const own = 'virtual:' + text.uri;
          virtualTabs.set(own, tab.view);
          editable.set(own, id);
          return own;
        }
        const editor = editorOf(tab.path, tab.view);
        editable.set(editor, id);
        return editor;
      }
      // A file of a list can have an editor inside of the tab.
      if (tab.kind === 'changes') return groups && tab.view ? editorOf(tab.path, tab.view) : null;
      // The cell with the cursor is the text editor of a notebook.
      const path = tab.kind === 'notebook' ? tab.cell
        : tab.kind === 'searchEditor' ? tab.text : tab.kind === 'text' && tab.path;
      if (!path) return null;
      return groups ? editorOf(path, tab.id) : path;
    });
    diffViews = comparisons;
    const delta = {};
    await diffDocuments.sync(comparisons, delta);
    const selected = editors[index] ?? null;
    if (groups) {
      // Keep selections for hidden tabs until the tab itself is closed.
      const notebooks = new Set(tabs.filter(tab => tab.kind === 'notebook').map(tab => tab.id));
      for (const [id, { path, tabId }] of fileViews) {
        if (!retained.has(id) && !(isCell(path) && notebooks.has(tabId))) fileViews.delete(id);
      }
      const positions = new Map();
      for (const [column, group] of groups.entries()) {
        const id = editors[group.active];
        if (id) positions.set(id, isCell(fileViews.get(id)?.path) ? undefined : column);
      }
      for (const id of editors) {
        if (!positions.has(id)) pendingViewports.delete(fileViews.get(id) ?? diffViews.get(id) ?? virtualEditor(id));
      }
      layout = { selected, positions, paths, retained,
        notebooks: groups.map(group => tabs[group.active]).filter(tab => tab?.kind === 'notebook'), hasVisibleEditors: groups.some(group => group.active >= 0) };
    } else {
      // Older workbenches drive normal editor visibility via document/blur.
      if (!layout && tabs[index]?.kind !== 'diff' && !active?.startsWith('diff:') && !virtualEditor(selected) && !virtualEditor(active)) {
        if (Object.keys(delta).length) await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta(delta);
        return;
      }
      layout = undefined;
    }
    await focus(selected, delta);
    // Languages start for the texts of the comparisons on the screen.
    const compared = (groups ?? []).map(group => comparisonOf(editors[group.active])).filter(Boolean);
    for (const id of new Set(compared.flatMap(diffDocuments.languages))) await known(id);
  }

  async function acceptVisibleRanges(event) {
    const { path, tabId, uri, modified, version, model, ranges } = event;
    if (typeof tabId !== 'string' || !tabId || !Number.isSafeInteger(version) || !Array.isArray(ranges)) return;
    let id;
    if (modified !== undefined) {
      if (typeof modified !== 'string' || path !== undefined || uri !== undefined || model !== undefined) return;
      id = diffId(tabId, modified);
      if (diffViews.get(id)?.diffVersion !== version) return;
    } else if (typeof path === 'string' && path && uri === undefined && model === undefined) {
      id = fileId(path, tabId);
    } else if (path === undefined && typeof uri === 'string' && uri && Number.isSafeInteger(model)) {
      id = 'virtual:' + uri;
    } else return;
    const view = fileViews.get(id);
    const diff = diffViews.get(id);
    const doc = editorDocument(id);
    if (doc && (doc.expired || (!diff && (doc.model !== model || doc.version !== version)))) return;
    const viewport = viewports.get(id);
    if (!viewport) {
      // Layout and document can straddle the first measurement. Stage only
      // for a known opening view, never a hidden or already-closed tab.
      if (view && (doc ? !layout?.retained.has(id) : !view.modelClosed && layout?.positions.has(id))) {
        pendingViewports.set(view, event);
      } else if (diff && !doc && layout?.positions.has(id)) {
        pendingViewports.set(diff, event);
      } else if (uri && doc?.pending && !virtualTabs.has(id)) {
        pendingViewports.set(doc, event);
      }
      return;
    }
    if (!doc || viewport.tabId !== tabId || sameRanges(viewport.ranges, ranges)) return;
    const next = measuredRanges(diff?.snapshot ?? doc, event, diff);
    if (!next) return;
    viewport.ranges = next;
    await ext.ExtHostEditors.$acceptEditorPropertiesChanged(id, {
      selections: null, options: null, visibleRanges: next,
    });
  }

  /** The cursor or the part in sight has changed in one of the other editors. */
  async function editorMoved({ id, cursor: current, ranges, source }) {
    const doc = visible.has(id) && editorDocument(id);
    if (!doc) return;
    const next = selections(current), last = cursors.get(id);
    const viewport = viewports.get(id);
    const measured = ranges && !sameRanges(viewport.ranges, ranges) ? measuredRanges(doc, { ...doc, ranges }) : undefined;
    const moved = !sameSelections(selections(last ?? { }), next);
    if (!moved && !measured) return;
    cursors.set(id, current);
    if (measured) viewport.ranges = measured;
    await ext.ExtHostEditors.$acceptEditorPropertiesChanged(id, {
      selections: moved ? { selections: next, source: selectionSources.get(source) } : null, visibleRanges: measured ?? null, options: null,
    });
  }

  function captureSelection(event, prior) {
    const { path, tabId } = event;
    const id = tabId ? fileView(path, tabId, true)
      : path === active ? activeEditor : layout?.paths.get(path)?.id ?? path;
    const view = fileViews.get(id);
    const previous = view?.cursor ?? prior;
    const current = cursor(event);
    if (view) view.cursor = current;
    return { id, previous, current, source: selectionSources.get(event.selectionSource) };
  }

  async function notifySelection({ id, previous, current, source }) {
    if (!visible.has(id)) return;
    const next = selections(current);
    if (!sameSelections(selections(previous), next)) {
      await ext.ExtHostEditors.$acceptEditorPropertiesChanged(id, {
        selections: { selections: next, source }, visibleRanges: null, options: null,
      });
    }
  }

  async function acceptSelection(event) {
    const doc = docs.get(event.path) ?? virtualEditor(event.path);
    if (!doc || ((doc.uri || event.version != null) && event.version !== doc.version)
      || (event.model != null && doc.model !== event.model)) return;
    const change = captureSelection(event, cursor(doc));
    if (change.id === event.path || change.id === activeEditor || (event.path !== active && visible.has(change.id))) {
      Object.assign(doc, change.current);
      invalidateQueries();
    }
    await notifySelection(change);
  }

  async function updateEditorOptions(doc, prev) {
    const next = editorOptions(doc);
    const old = editorOptions(prev);
    if (next.tabSize === old.tabSize && next.insertSpaces === old.insertSpaces
      && next.originalIndentSize === old.originalIndentSize && next.lineNumbers === old.lineNumbers
      && next.cursorStyle === old.cursorStyle) return;
    for (const id of visible.keys()) {
      const shown = editorDocument(id);
      if (shown === doc || (doc.path && shown?.path === doc.path)) {
        await ext.ExtHostEditors.$acceptEditorPropertiesChanged(id, { options: next, selections: null, visibleRanges: null });
      }
    }
  }

  async function updateDocument(uri, prev, event, spans) {
    if (prev.encoding !== event.encoding) await ext.ExtHostDocuments.$acceptEncodingChanged(uri, event.encoding);
    if (prev.languageId !== event.languageId) await ext.ExtHostDocuments.$acceptModelLanguageChanged(uri, event.languageId);
    if (!prev.readonly !== !event.readonly) await ext.ExtHostDocuments.$acceptReadonlyStateChanged(uri, !!event.readonly);
    if (prev.version !== event.version || prev.text !== event.text || prev.crlf !== event.crlf) {
      await ext.ExtHostDocuments.$acceptModelChanged(uri, {
        versionId: event.version, changes: modelChanges(prev, event, spans), eol: eol(event.crlf),
      }, event.dirty);
    } else if (prev.dirty !== event.dirty) {
      await ext.ExtHostDocuments.$acceptDirtyStateChanged(uri, event.dirty);
    }
  }

  async function document(event) {
    const { path, text, version } = event;
    const uri = resourceOf(path);
    const prev = docs.get(path);
    if (prev && prev.version > version) return;
    event.encoding ??= 'utf8';
    event.crlf ??= text.includes('\r\n');
    event.indentation ??= prev?.indentation;
    event.lineNumbers = lineNumberStyle(event.lineNumbers, prev?.lineNumbers);
    event.cursorStyle = cursorStyle(event.cursorStyle, prev?.cursorStyle);
    const languageId = event.explicitLanguage ? event.languageId
      : prev?.languageId ?? quiet.get(path)?.chosenLanguage ?? contributedMode(path, text) ?? event.languageId;
    if (languageId !== event.languageId) {
      event.languageId = languageId;
      send({ type: 'mode', path, languageId, version });
    }
    const changedLanguage = prev?.languageId !== languageId;
    const change = captureSelection(event, prev);
    // Project the focused view's cursor for path-based language providers.
    // An edit from its sibling still replaces the shared text and version.
    if (prev && path === active && change.id !== activeEditor) {
      Object.assign(event, cursor(prev), { tabId: prev.tabId });
    }
    const { spans } = event;
    delete event.spans;
    // Change listeners can call setDecorations (or edit) before the upstream
    // notification resolves. Their coordinates belong to this new snapshot.
    const snapshot = diffDocuments.take(path);
    const silent = quiet.take(path);
    docs.set(path, event);
    if (prev) completions.changed(path, () => modelChanges(prev, event, spans));
    if (changedLanguage && path === active) {
      languageStatus.select(event);
      formatting.refresh();
    }
    invalidateQueries();
    if (silent?.version <= version) {
      // What an extension has read is shown now. It stays the same document.
      await updateDocument(uri, silent, event, spans);
      await focus(event.active ? change.id : activeEditor);
    } else if (!prev && (!snapshot || snapshot.version >= version)) {
      const delta = { addedDocuments: [addDocument(event)] };
      if (snapshot || silent) delta.removedDocuments = [uri];
      await focus(event.active ? change.id : activeEditor, delta);
    } else {
      // Promote a cached comparison in place using the native open result.
      // The editor stays read-only until the fresh contents are installed.
      await updateDocument(uri, prev ?? snapshot, event, spans);
      if (snapshot) await ext.ExtHostDocuments.$acceptReadonlyStateChanged(uri, !!event.readonly);
      await updateEditorOptions(event, prev ?? snapshot);
      await notifySelection(change);
      if (event.active || snapshot) await focus(event.active ? change.id : activeEditor);
    }
    if (changedLanguage) await known(languageId);
  }

  /** A text with this language is open. */
  async function known(languageId) {
    if (!languages.has(languageId)) {
      languages.add(languageId);
      await ext.ExtHostLanguages.$acceptLanguageIds([...languages]);
    }
    activateLanguage(languageId);
  }

  function activateLanguage(languageId) {
    // An activation handler can itself wait for an edit acknowledgement.
    const activation = Promise.all([activate('onLanguage:' + languageId), activate('onLanguage')]).catch(report);
    activating.add(activation);
    activation.finally(() => activating.delete(activation));
  }

  // New files without a name belong to the editor, so requests treat them
  // like files. Those that an extension creates are documents of the host.
  function ownKey(resource) {
    const uri = URI.revive(resource);
    const key = keyOf(uri);
    if (isReal(uri) || docs.has(key)) return key;
  }

  const opens = uri => !!ownKey(uri) || !!virtual.get(uri.toString()) || virtual.supports(uri.scheme) || !!diffDocuments.get(keyOf(uri));

  async function openFile(resource, show, options) {
    const path = ownKey(resource) ?? filePath(resource);
    const column = targetColumn(options?.position);
    const preview = typeof options?.pinned === 'boolean' ? !options.pinned : undefined;
    const existing = docs.get(path);
    const encoding = options?.encoding;
    const decode = encoding !== undefined && existing?.encoding !== encoding;
    let tabId;
    if (decode && existing?.dirty) {
      throw new Error('Cannot re-open a dirty text document with different encoding. Save it first.');
    }
    if (!existing || decode || (show && (active !== path || preview !== undefined)) || column !== undefined) {
      const event = { type: 'open', path };
      if (decode) event.encoding = encoding;
      if (preview !== undefined) event.preview = preview;
      // Whoever only wants to see a file can get one that has no text.
      if (options?.any) event.any = true;
      if (options?.background) {
        event.background = true;
      } else if (column !== undefined || options?.preserveFocus) {
        event.column = column;
        event.preserveFocus = !!options?.preserveFocus;
      }
      // A successful native reopen publishes its decoded snapshot before
      // acknowledging. Never resolve the API call with a stale cached model.
      const reply = await request(event);
      if (typeof reply.value === 'string') tabId = reply.value;
      const opened = docs.get(path);
      if (reply.ok && !opened && options?.any) return { path };
      if (!reply.ok || !opened || (decode && (opened === existing || !matchesEncoding(encoding, opened.encoding)))) {
        throw new Error('Cannot open ' + path + (decode ? ' as ' + encoding : ''));
      }
    }
    return { path, tabId, column };
  }

  async function open(resource, show = false, options) {
    if (!show && !ownKey(resource)) return keyOf(await virtual.open(resource));
    if (show && options?.selection && !options.background) {
      await showTextDocument(resource, options);
      return keyOf(URI.revive(resource));
    }
    return (await openFile(resource, show, options)).path;
  }

  /** The key of a text that the editor has. For a cell, its notebook opens. */
  async function openKey(resource, opts) {
    const uri = URI.revive(resource);
    if (!ownKey(uri) && isCell(keyOf(uri))) await openCell(uri, opts);
    return ownKey(uri);
  }

  async function showTextDocument(resource, opts, current = () => true) {
    if (!await openKey(resource, opts)) return virtual.show(resource, opts);
    const { path, tabId, column } = await openFile(resource, true, opts);
    if (!current()) return;
    // The returned tab may be unfocused. Never redirect a stale open
    // response to a different view of the same resource.
    const candidates = [...visible.keys()].filter(id => fileTarget(id)?.path === path);
    let id;
    if (tabId) {
      id = candidates.find(id => fileViews.get(id)?.tabId === tabId);
      if (id) fileViews.get(id).targeted = true;
    } else if (candidates.length === 1) {
      [id] = candidates;
    } else if (column >= 0) {
      id = candidates.find(id => visible.get(id) === column);
    } else if (column === -2 && opts?.preserveFocus) {
      const beside = candidates.filter(id => id !== activeEditor);
      if (beside.length === 1) [id] = beside;
    } else if (active === path) {
      id = activeEditor;
    }
    if (!id) return;
    const range = opts?.selection, doc = docs.get(path);
    if (range && doc) {
      const target = fileTarget(id), positions = new EditPositions(doc.text);
      const [anchor, activePosition] = positions.span(range).map(at => {
        const { lineNumber, column } = positions.getPosition(at);
        return { line: lineNumber - 1, character: column - 1 };
      });
      send({ type: 'selection', ...target, anchor, activePosition });
      // The caller sees it at once, and the window says the same in a moment.
      await acceptSelection({ path, tabId: target.tabId, anchor, activePosition });
    }
    return id;
  }

  // The commands that open something give their options alone or as a pair
  // with the column.
  async function show(resource, options, label) {
    const [position, opts] = Array.isArray(options) ? options : [options?.position, options];
    if (!await openKey(resource, { ...opts, position })) return virtual.show(resource, options, label);
    return showTextDocument(URI.revive(resource), { ...opts, position });
  }

  function editEditor(id, version, edits, opts) {
    if (virtualEditor(id)) return edit(id, version, edits, opts);
    const target = fileTarget(id);
    return target ? edit(target.path, version, edits, { ...opts, tabId: target.tabId }) : editShown(id, version, edits, opts);
  }

  // The file in a peek or in a list changes, wherever its text is.
  async function editShown(id, version, edits, opts) {
    const doc = visible.has(id) && more.document(id);
    if (!doc || doc.version !== version) return false;
    const path = doc.path;
    if (docs.get(path) === doc) return edit(path, version, edits, opts);
    if (quiet.get(path) !== doc) return false;
    return applyEdits(edits.map(({ range, text, template, keepWhitespace }) => ({
      resource: fileUri(path), versionId: version,
      textEdit: template === undefined ? { range, text } : { range, text: template, insertAsSnippet: true, keepWhitespace },
    }))).then(Boolean);
  }

  async function edit(path, version, edits, opts = {}) {
    const participant = saves.participant();
    const provider = virtualEditor(path);
    path = editorKey(path);
    if (participant && participant.current().path !== path) return false;
    const doc = provider ?? docs.get(path);
    if (!doc || doc.version !== version || (provider && (!provider.writable || !provider.displayed))) return false;
    const { text, tabstops, crlf, spans } = editTransaction(doc.text, edits, opts.setEndOfLine, path, doc.crlf,
      { format: opts.format, minimal: opts.format || opts.minimal });
    if (text === doc.text && !tabstops && (crlf === undefined || crlf === doc.crlf)) return true;
    if (provider && !tabstops && !opts.selection && !opts.format) {
      const { ok } = await request({
        type: 'workspaceEdit', changes: [], virtualChanges: [virtual.edit(provider, text, crlf, spans)],
      }, participant?.token);
      if (ok) participant?.edited(text, crlf);
      return ok;
    }
    const result = await request({
      type: 'edit', path, version, text, crlf, tabstops, spans, format: opts.format, selection: opts.selection, saveSession: provider ? undefined : participant?.session,
      tabId: opts.tabId ?? (path === active && (tabstops || opts.selection) ? fileTarget(activeEditor)?.tabId : undefined),
    }, participant?.token);
    if (participant) {
      if (result.ok) participant.edited(text, crlf);
    }
    return result.ok;
  }

  // Bind speech to one live native text editor and its exact selection.
  // Never redirect a delayed transcript to a different tab or a later caret.
  function speechTarget() {
    const id = activeEditor;
    if (!id || id.startsWith('diff:')) return;
    const doc = editorDocument(id);
    if (!doc || doc.secondary?.length || (doc.uri && doc.uri.scheme !== 'untitled')) return;
    const { version, text, model, anchor = start, activePosition = anchor } = doc;
    const before = selections(doc);
    const range = new Range(anchor.line + 1, anchor.character + 1, activePosition.line + 1, activePosition.character + 1);
    const positions = new EditPositions(text);
    const first = positions.offset(range.startLineNumber, range.startColumn);
    const last = positions.offset(range.endLineNumber, range.endColumn);
    const current = () => {
      const next = editorDocument(id);
      return id === activeEditor && next === doc && next.version === version && next.model === model &&
        next.text === text && sameSelections(before, selections(next));
    };
    return {
      current, selected: text.slice(first, last),
      insert(value) {
        if (!current()) return false;
        const lines = value.split('\n');
        const at = { line: range.startLineNumber + lines.length - 2,
          character: (lines.length === 1 ? range.startColumn - 1 : 0) + lines.at(-1).length };
        return editEditor(id, version, [{ range, text: value }], {
          selection: { before: [anchor, activePosition], after: [at, at] },
        });
      },
    };
  }

  async function setLanguage(path, languageId) {
    const doc = docs.get(path);
    if (!doc && virtual.get(path)) return virtual.setLanguage(resourceOf(path), languageId);
    if (!doc && quiet.get(path) && languages.has(languageId)) return quiet.setLanguage(path, languageId);
    if (!doc || !languages.has(languageId)) throw new Error('Unknown document or language');
    if (doc.languageId === languageId) return;
    if (isCell(path)) await setCellLanguage(resourceOf(path), languageId);
    else await document({ ...doc, active: path === active, languageId, explicitLanguage: true });
    send({ type: 'mode', path, languageId, version: doc.version });
  }

  const snippetCommands = createSnippetCommands({
    docs: texts, languages, selections, sameSelections, snippetFiles, open: openList, send, editEditor, setLanguage,
    hidden: path => completions.prefixes({ path }), focused: () => ({ path: editorKey(active), editor: activeEditor }),
  });

  function providers(registry, doc, recursive = false) {
    const matches = [];
    for (const [handle, selector] of registry) {
      const matched = rank(selector, doc);
      if (!matched) continue;
      // Recursive API calls are made by exclusive providers to delegate
      // to the other matching providers without calling themselves.
      if (selector.every(filter => filter.exclusive)) {
        if (!recursive) return [handle];
      } else matches.push([handle, matched]);
    }
    // Of equal ones, the newest comes first, and those of the app come last.
    const builtin = ([handle]) => +registry.get(handle).some(filter => filter.isBuiltin);
    return matches.reverse().sort((a, b) => b[1] - a[1] || builtin(a) - builtin(b)).map(([handle]) => handle);
  }

  // `force` writes text that is saved already, as the command does.
  async function save(path = active, force = false) {
    if (saves.participant() || diffDocuments.get(path)) return false;
    if (quiet.get(path)) return true;
    if (virtualEditor(path)) return virtual.save(virtualEditor(path), force);
    if (isCell(path)) return saveNotebook(docs.get(path)?.notebook.uri);
    if (isUntitled(path)) return !!docs.has(path) && (await saveAsPrompt({ kind: 'text', path, version: docs.get(path).version })).ok;
    if (!force && isAnyFile(path) && docs.get(path)?.dirty === false) return true;
    return !!path && !path.startsWith('diff:') && (await request({ type: 'saveRequest', path })).ok;
  }

  const versionsOfDocuments = texts.versions;
  const encodingAt = path => fileEncodings(configuration, containingFolder(folders, path))(path);
  function usualCrlf(path, languageId) {
    const eol = documentSettings(configuration, { path, languageId }).getValue('files.eol');
    return eol === '\r\n' || eol !== '\n' && process.platform === 'win32';
  }
  // Zero turns the listeners off.
  function participantTimeout() {
    const value = documentSettings(configuration, {}).getValue('files.participants.timeout');
    return Number.isFinite(value) && value >= 0 ? Math.min(value, 2 ** 31 - 1) : 60000;
  }
  const participants = participantProgress(send);
  const resourceContext = versions => ({
    docs, versions, active, folders, request, send, ext, editTransaction, encodingAt, participantTimeout, participantProgress: participants,
    fileChoice, applyEdits, applyInOrder, trashes,
  });
  const trashes = () => documentSettings(configuration, {}).getValue('files.enableTrash') !== false;
  const { applyInOrder, questions } = createFileEdits({
    ext, disk, documents: virtual, trusted, send, usesTrash: trashes, confirm: labels => confirmEdits(labels, request),
    applyText: edits => makeEdits(edits, versionsOfDocuments(), undefined, { reviewed: true }),
    participate: (kind, pairs) => joinOperation(kind, pairs, resourceContext(versionsOfDocuments())),
  });
  const applyMixed = createMixedEdits({
    questions, trusted, send, confirm: labels => confirmEdits(labels, request), applyCells: applyNotebookEdits,
    applyOthers: edits => makeEdits(edits, versionsOfDocuments(), undefined, { reviewed: true, asked: true }),
  });

  // A file without an editor is changed from what is on the disk. That has to
  // be what the extension has read, so its version isn't needed any more.
  async function settle(edits) {
    const paths = edits.filter(e => e.textEdit && e.versionId != null && isReal(e.resource)).map(e => ownKey(e.resource));
    await quiet.changed([...new Set(paths)]);
    return edits.map(e => {
      const doc = e.textEdit && e.versionId != null && isReal(e.resource) && quiet.get(ownKey(e.resource));
      return doc?.version === e.versionId ? { ...e, versionId: undefined } : e;
    });
  }

  async function fromDisk(path) {
    const meta = await stat(path);
    if (!meta.isFile() || meta.size > mostText) throw new Error('Not an editable text file');
    return decodeText(await readFile(path), encodingAt(path));
  }

  const inOrder = createEditOrder();
  const applySequence = editSequences({
    docs, virtual, diffDocuments, settle, fromDisk, editTransaction, request, participant: () => saves.participant(),
  });

  const refactorPreview = createRefactorPreview({
    docs, virtual, folders: seenFolders, request, send,
    exists: uri => uri.scheme === 'file' ? stat(uri.fsPath).then(() => true, () => false) : disk.files.exists(uri),
    async readText(file) {
      if (isFile(file)) return (await fromDisk(file)).text;
      const { value } = await disk.files.readFile(resourceOf(file), { limits: { size: mostText } });
      return decodeText(Buffer.from(value.buffer), encodingAt(file)).text;
    },
  });

  // Files that a refactoring changed are saved, so that others see all of it.
  // Tabs that only appeared because of it can go.
  async function saveRefactored(edits, before) {
    if (documentSettings(configuration, {}).getValue('files.refactoring.autoSave') === false) return;
    const uris = edits.map(e => URI.revive(e.resource ?? e.newResource ?? e.oldResource));
    const paths = [...new Set(uris.filter(isReal).map(keyOf))];
    if (paths.length < 2) return;
    await Promise.all(paths.filter(path => docs.get(path)?.dirty).map(save));
    const opened = paths.filter(path => !before.has(path) && docs.has(path));
    if (opened.length) send({ type: 'refactored', paths: opened });
  }

  // Resolves with null if the user looked at the changes and discarded them.
  async function applyEdits(edits, versions = versionsOfDocuments(), guard, { preview, refactoring, title } = {}) {
    const before = new Set(versions.keys());
    if ((preview || wantsReview(edits)) && !saves.participant() && !edits.some(e => e.cellEdit)) {
      edits = await refactorPreview.review(edits);
      if (!edits) return null;
      versions = versionsOfDocuments();
      guard = undefined;
      if (!await makeEdits(edits, versions, guard, { title, reviewed: true })) return false;
    } else if (!await makeEdits(edits, versions, guard, { title })) return false;
    if (refactoring) await saveRefactored(edits, before);
    return true;
  }

  // The window compares a closed file with its bytes on the disk. It can't do
  // that at once on another computer, so such files open first.
  async function openThere(edits, versions) {
    for (const { resource, versionId } of edits) {
      const uri = URI.revive(resource), path = isThere(uri) && keyOf(uri);
      if (!path || docs.has(path) || versionId != null) continue;
      await openFile(uri, false, { background: true });
      versions.set(path, docs.get(path)?.version);
    }
  }

  // Keep all changes in editors. The native transaction validates these
  // versions and disk snapshots again before changing the first buffer.
  async function makeEdits(edits, versions, guard, { title, reviewed, asked }) {
    if (!edits.length) return true;
    edits = await settle(edits);
    // A comparison is not an unopened disk file. Reject even unversioned
    // text edits instead of applying stale coordinates to the disk contents.
    if (edits.some(e => e.textEdit && e.resource?.scheme === 'file' && diffDocuments.get(filePath(e.resource)))) return false;
    if (edits.some(e => e.cellEdit) || isMixed(edits)) {
      if (saves.participant()) return false;
      return isMixed(edits) ? applyMixed(edits).catch(() => false) : applyNotebookEdits(edits);
    }
    if (edits.some(e => e.oldResource || e.newResource || e.metadata?.needsConfirmation)) {
      if (saves.participant()) return false;
      try {
        const context = { ...resourceContext(versions), title, reviewed, asked };
        if (guard) context.request = event => guard.current() ? request(event, guard.token) : { ok: false };
        return await applyResources(edits, context);
      } catch { return false; }
    }
    await openThere(edits, versions);
    const groups = new Map();
    const providerGroups = new Map();
    for (const e of edits) {
      if (!e.textEdit || e.metadata?.needsConfirmation || !e.resource?.scheme) return false;
      const path = ownKey(e.resource);
      if (!path) {
        const doc = await virtual.present(URI.revive(e.resource)).catch(() => undefined);
        if (!doc?.writable || (!doc.displayed && !doc.draft) || (e.versionId != null && e.versionId !== doc.version)) return false;
        if (!providerGroups.has(doc)) providerGroups.set(doc, []);
        providerGroups.get(doc).push(e.textEdit);
        continue;
      }
      if (e.versionId != null && e.versionId !== versions.get(path)) return false;
      if (!groups.has(path)) groups.set(path, []);
      groups.get(path).push(e.textEdit);
    }
    const participant = saves.participant();
    if (participant) {
      const { path, version } = participant.current();
      const own = providerGroups.size === 1 && !groups.size && virtual.get(path);
      if (own && providerGroups.has(own)) return edit('virtual:' + path, version, providerGroups.get(own));
      if (providerGroups.size || groups.size !== 1 || !groups.has(path)) return false;
      return edit(path, version, groups.get(path), { minimal: path === active });
    }
    if (providerGroups.size === 1 && !groups.size) {
      const [[doc, group]] = providerGroups, id = 'virtual:' + doc.uri;
      if (doc.displayed && id === activeEditor) return edit(id, doc.version, group, { minimal: true });
    }
    const virtualChanges = [];
    const draftChanges = [];
    for (const [doc, group] of providerGroups) {
      const { text, crlf, spans } = editTransaction(doc.text, group, undefined, doc.uri.path, doc.crlf);
      if (text !== doc.text || (crlf !== undefined && crlf !== doc.crlf)) {
        (doc.displayed ? virtualChanges : draftChanges).push(virtual.edit(doc, text, crlf, spans));
      }
    }
    const changes = [];
    for (const [path, group] of groups) {
      const version = versions.get(path);
      const doc = docs.get(path);
      if (version !== doc?.version) return false;
      let disk;
      if (!doc) {
        try {
          disk = await fromDisk(path);
        } catch { return false; }
      }
      const source = doc?.text ?? disk.text;
      // Like Code - OSS, look for smaller edits in the active editor only.
      const result = editTransaction(source, group, undefined, path, doc?.crlf, { minimal: path === active });
      const tabstops = path === active ? result.tabstops : undefined;
      if (result.text !== source || tabstops || (result.crlf !== undefined && result.crlf !== doc?.crlf)) {
        const selection = path === guard?.path ? { before: guard.before } : undefined;
        const tabId = path === active && (tabstops || selection) ? fileTarget(activeEditor)?.tabId : undefined;
        changes.push({ path, tabId, version, original: disk?.original, encoding: disk?.encoding, text: result.text, crlf: result.crlf,
          spans: doc && result.spans, tabstops, selection });
      }
    }
    if (guard && !guard.current()) return false;
    if (draftChanges.length) {
      return virtual.applyDrafts(draftChanges, async () =>
        (!changes.length && !virtualChanges.length) || (await request({ type: 'workspaceEdit', title, changes, virtualChanges })).ok);
    }
    if (virtualChanges.length) return (await request({ type: 'workspaceEdit', title, changes, virtualChanges })).ok;
    if (!changes.length) return true;
    if (changes.length === 1 && changes[0].version != null) {
      return (await request({ type: 'edit', ...changes[0] })).ok;
    }
    return (await request({ type: 'workspaceEdit', title, changes })).ok;
  }

  const offers = createOffers(providers);
  const {
    language, cancelLookup, stopLookup, invalidateLookup, services, unregister, hierarchies, renameSuggestions, linkedEditing, cellValues, api, runApi,
    actionProviders, apiQueries, hovers, codeActions, editorFeatures, placeTexts, foundNames,
  } = createLanguage({
    ...context, elsewhere: seenText, request, execute, readDocument, applyEdits, background, workspaceSymbols, formatting, edit, selections, sameSelections, lookup, fromDisk, snippetFiles, opens, readText: virtual.read, tokenKinds, offers,
  });
  const transfers = createTransferEdits({ places: { folders: seenFolders, service: () => disk.files }, ...context, request, applyEdits, selections, sameSelections, endpoints, versionsOfDocuments });
  queries.push(apiQueries, transfers, renameSuggestions, codeActions, editorFeatures);
  const saves = createSavePipeline({ ...context, texts, actionProviders, applyEdits, execute, formatting, request, report });

  return {
    async saveAll() {
      const dirty = [...docs].filter(([id, doc]) => doc.dirty && isFile(id)).map(([id]) => id);
      for (const doc of virtual.dirty()) dirty.push('virtual:' + doc.uri.toString());
      return (await Promise.all(dirty.map(id => save(id)))).every(Boolean);
    },
    announceFiles: disk.announce,
    prepareCopy: transfers.prepareCopy, clearCopy: transfers.clearCopy,
    paste: transfers.paste, drop: transfers.drop, automaticPaste: transfers.automaticPaste, changeTransfer: transfers.changeTransfer,
    stopTransfer: transfers.stopTransfer,
    /** The commands of the editor itself treat the cells of notebooks alone. */
    activeDocument, enteredText, shownDocuments, comparedEditor, speechTarget,
    putCell: (book, cell) => { cells.put(book, cell); invalidateQueries(); },
    /** The cells of this notebook have changed, or others are on the screen. */
    async syncCells(book) {
      const gone = cells.sync(book);
      for (const [id, { path }] of fileViews) if (gone.includes(path)) fileViews.delete(id);
      if (layout?.notebooks.some(tab => tab.notebookId === book.id) || gone.includes(active)) await focus(activeEditor);
      else invalidateQueries();
    },
    virtual, quiet, show, showTextDocument, files: disk.files, reach: disk.reach, text: path => docs.get(path)?.text,
    encodingAt,
    openFiles: () => new Map([...docs].filter(([id]) => isFile(id)).map(([path, doc]) => [path, doc.text])),
    editorDocument, visibleEditors: () => visible, diffTab: id => diffViews.get(id), comparisonOf, diffDocument: diffDocuments.get,
    editorTabId: id => editorTabId(id) ?? (legacyTextTab?.path === id ? legacyTextTab.id : undefined),
    syncEditors, saves, cancelProgress: participants.cancelProgress,
    async prepareExplorer(event) {
      const state = resourceContext(versionsOfDocuments());
      // An immediate F2 after opening a file can reach the extension host
      // before its language providers have registered their file listeners.
      if (activating.size) await raceTimeout(Promise.all([...activating]), 2000);
      return prepareExplorer(event, state);
    },
    formatting, format: formatting.format,
    /** What cells of notebooks share with documents. */
    forCells: { docs, formatting, applyEdits, editTransaction, saveActions, runActions: saves.runActions, symbols: documentSymbols,
      values: { provided: cellValues, show: inlayHints.setNotes, comments: comments.get } },
    focusLost: () => saves.focusLost(active),
    hasSelection() {
      const { anchor, activePosition } = texts.get(editorKey(active)) ?? {};
      return !!activePosition && !!anchor && (anchor.line !== activePosition.line || anchor.character !== activePosition.character);
    },
    save, open, completions, inline, signatures, documentSymbols, workspaceSymbols,
    documentColors,
    semanticTokens, unpairedBrackets, inspectTokens, logGrammars: grammars.log,
    /** The colors of languages that came later. */
    renewGrammars() {
      renewLanguages();
      grammars.renew();
    },
    folding, codeLenses, syntaxScopes,
    selectionRanges, inlayHints, documentHighlights, documentLinks, snippetCommands, language, cancelLookup, stopLookup, hovers, codeActions, hierarchies, renameSuggestions, linkedEditing, api, runApi,
    cancelQueries() {
      cancelLookup();
      saves.shutdown();
      for (const query of queries) query.cancel();
      workspaceSymbols.cancel();
      hierarchies.dismiss();
    },
    opens, placeTexts, owns: uri => !!ownKey(uri), has: path => docs.has(path), openTexts: () => texts.values().map(doc => doc.path), isDirty: path => docs.get(path)?.dirty,
    activeFile: () => isFile(active) ? docs.get(active)?.path : undefined,
    events: {
      document, diffDocument: diffDocuments.stage, moreEditors: more.accept, selection: acceptSelection, visibleRanges: acceptVisibleRanges,
      async editorOptions({ path, version, indentation, lineNumbers, cursorStyle: cursor }) {
        const doc = docs.get(path) ?? virtual.get(path);
        if (!doc || doc.version !== version) return;
        const previous = { ...doc };
        doc.indentation = indentation ?? doc.indentation;
        doc.lineNumbers = lineNumberStyle(lineNumbers, doc.lineNumbers);
        doc.cursorStyle = cursorStyle(cursor, doc.cursorStyle);
        await updateEditorOptions(doc, previous);
      },
      virtualChanged: virtual.changed,
      virtualLanguage: ({ uri, languageId }) => virtual.setLanguage(URI.parse(uri, true), languageId),
      virtualSelection: event => acceptSelection({ ...event, path: 'virtual:' + event.uri }),
      blur: () => focus(null),
      heldReadonly: ({ path, readonly }) => quiet.setReadonly(path, readonly),
      async close({ path }) {
        saves.cancel({ path });
        const { version } = docs.get(path) ?? {};
        if (docs.delete(path)) {
          newest.set(path, version);
          for (const view of fileViews.values()) if (view.path === path) {
            view.cursor = undefined;
            view.modelClosed = true;
            pendingViewports.delete(view);
          }
          const delta = { removedDocuments: [resourceOf(path)] };
          diffDocuments.restore(path, delta);
          await focus(path === active ? null : activeEditor, delta);
          more.reread();
        }
      },
      async save({ path }) {
        const doc = docs.get(path);
        if (doc) {
          doc.dirty = false;
          await ext.ExtHostDocuments.$acceptModelSaved(fileUri(path));
        }
      },
    },
    services: {
      ...virtual.services,
      MainThreadLanguages: {
        async $changeLanguage(resource, languageId) {
          const path = ownKey(resource), uri = URI.revive(resource);
          if (path) return setLanguage(path, languageId);
          // A notebook can be there without an editor.
          const isCellAlone = cellDocument(uri) && languages.has(languageId);
          return isCellAlone ? setCellLanguage(uri, languageId) : virtual.setLanguage(uri, languageId);
        },
        ...languageStatus.service,
        ...syntaxTokens,
      },
      MainThreadDocuments: {
        $tryCreateDocument: options => virtual.createDraft(options),
        async $tryOpenDocument(uri, options) {
          uri = URI.revive(uri);
          if (!isReal(uri)) return ownKey(uri) || diffDocuments.get(keyOf(uri)) ? uri : virtual.open(uri, options);
          const encoding = openEncoding(options?.encoding);
          const path = keyOf(uri);
          // The window reads a file in another encoding than its usual one.
          if (encoding === undefined) await quiet.open(path);
          else await open(uri, false, { encoding, background: true });
          return fileUri(path);
        },
        $trySaveDocument: uri => save(keyOf(URI.revive(uri))),
      },
      MainThreadTextEditors: {
        ...decorations.services,
        $trySetOptions(id, options) {
          const target = fileTarget(id) ?? textTarget(id) ?? openTarget(id);
          if (target) send({ type: 'editorOptions', ...target, version: texts.get(target.path).version, options });
        },
        $tryApplyEdits: editEditor,
        $tryInsertSnippet(id, version, template, ranges, options) {
          return editEditor(id, version, ranges.map(range => ({ range, template, keepWhitespace: options?.keepWhitespace })));
        },
        $tryShowTextDocument: showTextDocument,
        // Legacy TextEditor.show opens the model in the requested column.
        // hide closes only the originating tab, including a comparison.
        async $tryShowEditor(id, position) {
          if (!visible.has(id)) return;
          const doc = editorDocument(id);
          if (doc) await showTextDocument(doc.uri ?? resourceOf(doc.path), { position, preserveFocus: false });
        },
        async $tryHideEditor(id) {
          if (!visible.has(id)) return;
          const tabId = comparisonOf(id)?.id ?? editorTabId(id) ?? (legacyTextTab?.path === id ? legacyTextTab.id : undefined);
          if (tabId) await closeTab(tabId);
        },
        $tryRevealRange(id, range, kind) {
          if (!visible.has(id)) return;
          const diff = diffViews.get(id);
          const doc = virtualEditor(id);
          const target = fileTarget(id);
          const extra = moreTarget(id) && more.target(id);
          if (!target && !doc && !extra && diff?.diffVersion == null) return;
          send({
            ...(extra ? { type: 'moreReveal', ...extra } : diff ? { type: 'diffReveal', tabId: diff.id, modified: diff.modified, version: diff.diffVersion }
              : doc ? { type: 'virtualReveal', uri: doc.uri.toString() } : { type: 'revealRange', ...target }),
            kind,
            start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
            end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
          });
        },
        $trySetSelections(id, [first, ...others]) {
          const target = fileTarget(id);
          const extra = visible.has(id) && more.target(id);
          if (extra && first) return send({ type: 'moreSelect', ...extra, selections: [first, ...others].map(endpoints) });
          const doc = target ? docs.get(target.path) : virtualEditor(id);
          if (!doc || !visible.has(id) || !first) return;
          const [anchor, activePosition] = endpoints(first);
          send({
            ...(doc.uri ? { type: 'virtualSelection', uri: doc.uri.toString(), model: doc.model } : { type: 'selection', ...target }),
            version: doc.version, anchor, activePosition, secondary: others.map(endpoints),
          });
        },
      },
      MainThreadBulkEdits: {
        $tryApplyWorkspaceEdit({ value: { edits } }, group, refactoring, undoStopBefore, undoStopAfter) {
          if ((undoStopBefore === false || undoStopAfter === false) && singleTextResource(edits)) {
            return inOrder(edits, () => applySequence([{ edit: { edits }, undoStopBefore, undoStopAfter }]));
          }
          return inOrder(edits, () => applyEdits(edits, undefined, undefined, { refactoring }).then(Boolean));
        },
        $tryApplyWorkspaceEditSequence: ({ value }) => inOrder(value.flatMap(({ edit }) => edit.edits), () => applySequence(value)),
      },
      MainThreadLanguageFeatures: offers.watch({
        ...services,
        ...transfers.services,
        ...documentSymbols.services,
        ...selectionRanges.services,
        ...documentColors.services,
        ...semanticTokens.services,
        ...folding.services,
        ...codeLenses.services,
        ...inline.services,
        ...inlayHints.services,
        ...documentHighlights.services,
        ...documentLinks.services,
        ...workspaceSymbols.services,
        ...formatting.services,
        $registerCompletionsProvider: completions.register,
        $registerSignatureHelpProvider: signatures.register,
        $setLanguageConfiguration: comments.register,
        $unregister(handle) {
          comments.unregister(handle);
          formatting.unregister(handle);
          for (const query of queries) query.unregister(handle);
          workspaceSymbols.unregister(handle);
          unregister(handle);
        },
      }),
    },
  };
}
