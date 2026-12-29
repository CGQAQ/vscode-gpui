// The extension host owns serializer and kernel implementations. Keep binary
// output and metadata on this side of the pipe, including formats GPUI cannot draw.
import { targetColumn } from './tabs.mjs';
import { cellChanges, noRun } from './notebook-cells.mjs';
import { createMetadata } from './notebook-metadata.mjs';
import { createComparisons } from './notebook-compare.mjs';
import { editsTo, notebookEdits } from './notebook-edits.mjs';
import { createDrafts, digest } from './notebook-drafts.mjs';
import { createCellFailures } from './notebook-failures.mjs';
import { createNotebookFormatting } from './notebook-formatting.mjs';
import { createNotebookIndentation } from './notebook-indentation.mjs';
import { notebookProviders } from './notebook-providers.mjs';
import { createNotebookSymbols } from './notebook-symbols.mjs';
import { createTextChanges } from './notebook-texts.mjs';
import { createKernelMemory } from './notebook-kernel-memory.mjs';
import { interactiveMenus, notebookMenus } from './notebook-menus.mjs';
import { createNotebookKernels } from './notebook-kernels.mjs';
import { createNotebookVariables } from './notebook-variables.mjs';
import { createCellValues } from './notebook-values.mjs';
import { createNotebookStatus } from './notebook-status.mjs';
import { createRenderers } from './notebook-renderers.mjs';
import { createOutputs, textsOf } from './notebook-outputs.mjs';
import { bookOf, createNotebookEditors, describeEditors, firstEditor } from './notebook-editors.mjs';
import { cellAddress, cellKey, forgetKeys } from './cell-texts.mjs';
import { createInteractive, INTERACTIVE } from './interactive.mjs';
import { boxOf, cellsAbove, makeScratch, REPL } from './repl.mjs';
import { cellCommands } from './cell-commands.mjs';
import { documentSettings } from './settings.mjs';
import { randomUUID } from 'node:crypto';
import { promises as fs } from 'node:fs';
import { basename, dirname, isAbsolute, join, matchesGlob } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { ConfigurationTarget } from 'vs/platform/configuration/common/configuration.js';
import { SaveReason } from 'vs/workbench/common/editor.js';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { Schemas } from 'vs/base/common/network.js';
import { isTextStreamMime } from 'vs/base/common/mime.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { SerializableObjectWithBuffers as Envelope } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';
import { NOTEBOOK_EDITOR_ID, INTERACTIVE_WINDOW_EDITOR_ID, REPL_EDITOR_ID, CellKind, CellUri, NotebookCellsChangeType as Change, compressOutputItemStreams } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { CellExecutionUpdateType as Update } from 'vs/workbench/contrib/notebook/common/notebookExecutionService.js';
import { change, filePath } from './documents.mjs';
import { drawDiagrams } from './diagrams/notebook.mjs';
import { readFormulas } from './formulas/formulas.mjs';
import { isAddress, isThere } from './remote/authorities.mjs';
import { replaceFile } from './replace-file.mjs';
import { reasons } from './save.mjs';
import { say } from './words.mjs';

const limit = 64 * 1024 * 1024;
const token = CancellationToken.None;
const richBudget = 32 * 1024 * 1024;
/** The file that the workbench means. One that isn't on this computer has an address. */
const fileOf = path => isAddress(path) ? URI.parse(path, true) : URI.file(path);
/** What the workbench calls the file of a notebook. Others have an address that only their extension knows. */
const placeOf = ({ path, provided, uri }) => path ?? (provided && isThere(uri) ? uri.toString() : undefined);
const clean = (metadata, transient) => Object.fromEntries(
  Object.entries(metadata ?? {}).filter(([key]) => !transient?.[key]));

async function read(path) {
  const stat = await fs.stat(path);
  if (!stat.isFile() || stat.size > limit) throw new Error('Expected a notebook file up to 64 MiB');
  return fs.readFile(path);
}

// Write a sibling first. Reject external modifications and preserve permissions.
// A file that is gone is made again.
async function persist(book, data, overwrite) {
  const path = book.path;
  const stat = await fs.lstat(path).catch(error => { if (error.code !== 'ENOENT') throw error; });
  if (stat && (!stat.isFile() || !(stat.mode & 0o222))) throw new Error('Notebook is read-only');
  if (data.length > limit) throw new Error('Serialized notebook exceeds 64 MiB');
  if (!stat) await fs.mkdir(dirname(path), { recursive: true });
  const tmp = join(dirname(path), '.notebook-' + randomUUID());
  const out = await fs.open(tmp, 'wx', stat ? 0o600 : 0o666);
  try {
    try {
      await out.writeFile(data);
      if (stat) await out.chmod(stat.mode & 0o777);
      await out.sync();
    } finally { await out.close(); }
    if (stat && !overwrite && !(book.saved && (await read(path)).equals(book.saved))) {
      throw Object.assign(new Error('Notebook changed on disk. Save cancelled.'), { newer: true });
    }
    if (book.closed) throw new Error('Notebook closed during save');
    await replaceFile(tmp, path);
    book.saved = data;
    book.base = undefined;
  } finally { await fs.rm(tmp, { force: true }); }
}

// Save As always creates a new file. Linking a complete, synced sibling
// publishes the bytes only if the target is still absent at commit time.
async function publishCopy(path, { book, bytes, versionId, revision }) {
  const parent = dirname(path);
  if (!isAbsolute(path) || URI.file(await fs.realpath(parent)).fsPath !== parent) {
    throw new Error('Choose a destination in an existing local folder.');
  }
  const tmp = join(parent, '.notebook-' + randomUUID());
  const out = await fs.open(tmp, 'wx', 0o600);
  try {
    try {
      await out.writeFile(bytes);
      await out.sync();
    } finally { await out.close(); }
    if (book.closed || versionId !== book.versionId || revision !== book.revision) {
      throw new Error('Notebook changed during Save As. Try again.');
    }
    await fs.link(tmp, path).catch(error => {
      if (error.code === 'EEXIST') throw new Error('Destination already exists. Choose a new notebook name.');
      throw error;
    });
  } finally { await fs.rm(tmp, { force: true }); }
}

// A kernel can print in many small pieces, and take back the line before.
function joinStreams(items) {
  if (items.length < 2 || !items.every(({ mime }) => isTextStreamMime(mime))) return items;
  const kinds = Map.groupBy(items, ({ mime }) => mime);
  return [...kinds].map(([mime, parts]) => ({ mime,
    valueBytes: compressOutputItemStreams(parts.map(part => part.valueBytes.buffer)).data }));
}

function toModel(book, cell) {
  return { ...cell, uri: CellUri.generate(book.uri, cell.handle),
    source: cell.source.split(/\r\n|\r|\n/), eol: cell.source.includes('\r\n') ? '\r\n' : '\n' };
}

/** Outputs that the extensions for Jupyter can show, as in VS Code. */
const ofJupyter = new Set(['application/geo+json', 'application/vdom.v1+json', 'application/vnd.dataresource+json',
  'application/vnd.plotly.v1+json', 'application/vnd.vega.v2+json', 'application/vnd.vega.v3+json',
  'application/vnd.vega.v4+json', 'application/vnd.vega.v5+json', 'application/vnd.vegalite.v1+json',
  'application/vnd.vegalite.v2+json', 'application/vnd.vegalite.v3+json', 'application/vnd.vegalite.v4+json',
  'application/x-nteract-model-debug+json', 'image/svg+xml', 'text/latex', 'text/vnd.plotly.v1+html',
  'application/vnd.jupyter.widget-view+json', 'application/vnd.code.notebook.error']);

export function createNotebooks({ ext, features, execute, activate, send, request, saveAsPrompt, report, dispatch, extensions, far, configuration, saveSetting, menusChanged,
  putCell, syncCells, kernelFile, files, closeTab, setContext, storage, variableMenu, sourceMenu, isDebugging, problems }) {
  const serializers = new Map();
  const kernels = new Map();
  const executions = new Map();
  const providers = notebookProviders({ files, limit });
  const books = new Map();
  const opening = new Map();
  // The editor of interactive windows has no files of its own.
  const types = extensions.flatMap(e => e.contributes?.notebooks ?? []);
  const hasJupyter = () => extensions.some(({ identifier }) => identifier?.value.toLowerCase() === 'ms-toolsai.jupyter');
  const creatable = type => type !== INTERACTIVE && type !== REPL;
  /** Such notebooks open only when somebody asks for them. */
  const isOptional = type => ![undefined, 'default'].includes(types.find(own => own.type === type)?.priority);
  const api = ext.ExtHostNotebook;
  const documents = ext.ExtHostNotebookDocuments;
  const controllers = ext.ExtHostNotebookKernels;
  const notify = (book, op, fields = {}) => send({ type: 'notebook', event: { id: book.id, op, ...fields } });
  const renderers = createRenderers({ extensions, far, files, ext, books, notify, activate, kernels });
  const outputs = createOutputs({ renderers, reader: process.env.CODE_GPUI_SCREEN_READER === '1', displayOrder() {
    const order = documentSettings(configuration, {}).getValue('notebook.displayOrder');
    return Array.isArray(order) ? order.filter(mime => typeof mime === 'string') : [];
  } });
  delete process.env.CODE_GPUI_SCREEN_READER;
  const drawAgain = () => { for (const book of books.values()) if (book.attached) refreshPreloads(book); };
  const misses = ({ viewType }) => viewType === 'jupyter-notebook' && !hasJupyter();
  const runtime = createNotebookKernels({ books, kernels, controllers, request, execute, send, report,
    active: () => editors.active(), menusChanged, refreshPreloads, sourceMenu, misses, memory: createKernelMemory(kernelFile, report), variablesChanged: book => variables.kernelChanged(book),
    kernelChanged(book) {
      interactive.kernelChanged(book);
      variables.kernelChanged(book);
    } });
  const setting = name => documentSettings(configuration, {}).getValue(name);
  const failures = createCellFailures({ problems, isWanted: () => setting('notebook.cellFailureDiagnostics') !== false,
    uriOf: (book, cell) => CellUri.generate(book.uri, cell.handle) });
  const variables = createNotebookVariables({ kernels: runtime, active: () => editors.active(), isVisible: book => editors.shown(book).length > 0,
    isBusy: runtime.busy, send, report, menu: variableMenu, execute, setContext,
    isWanted: book => !!book.repl || !!setting('notebook.variablesView') || !!setting('notebook.experimental.variablesView') });
  const values = createCellValues({ ...features.values, docs: features.docs, mode: () => setting('notebook.inlineValues'),
    kernels: runtime, isDebugging, report });
  const drafts = createDrafts({ notify, placeOf, serialize: book => serialize(book, book.serializer),
    sizeLimit: () => setting('notebook.backup.sizeLimit') ?? 10000 });
  const interactive = createInteractive({ ext, books, serializers, register, reopen: create, show, close, kernels: () => runtime,
    configuration, send, putCell, changeModel, toModel, activate, dispatch, setContext, storage, report });
  function cellPreview(book, cell, budget = { bytes: richBudget }, changed = true) {
    const { executionOrder, runStartTime, runEndTime } = cell.internalMetadata ?? {};
    const last = { order: executionOrder ?? undefined, started: runStartTime ?? undefined, ended: runEndTime ?? undefined,
      clock: runEndTime == null ? undefined : new Date(runEndTime).toLocaleTimeString() };
    // A kernel start/end signal does not replace live interactive output.
    if (!changed && [...book.renderers.values()].some(slot => slot.handle === cell.handle)) {
      return { ...last, preservePreview: true };
    }
    renderers.clear(book, cell.handle);
    return { ...last, ...outputs.preview(book, cell, budget) };
  }

  /** What the workbench has to know of a cell that it shows for the first time. */
  function describe(book, cell, budget) {
    const markup = cell.cellKind === CellKind.Markup;
    return {
      handle: cell.handle, language: cell.language, markup, version: cell.version, text: cell.source.replace(/\r\n|\r/g, '\n'),
      ...(markup && { attachments: attachments(cell) }), ...cellPreview(book, cell, budget),
    };
  }

  /** The pictures inside a Markdown cell of a Jupyter notebook, by name. */
  function attachments(cell) {
    if (!cell.source.includes('attachment:')) return;
    cell.pictures = cell.metadata?.attachments;
    const found = {};
    for (const [name, kinds] of Object.entries(cell.pictures ?? {})) {
      const [mime, data] = Object.entries(kinds ?? {}).find(([mime]) => mime.startsWith('image/')) ?? [];
      if (typeof data === 'string' && data.length <= limit) found[name] = `data:${mime};base64,${data}`;
    }
    return found;
  }
  // They can come later, for example with a pasted picture.
  function tellPictures(book, cells = book.cells) {
    for (const cell of book.attached ? cells : []) {
      if (cell.cellKind !== CellKind.Markup || cell.pictures === cell.metadata?.attachments) continue;
      const found = attachments(cell);
      if (found) notify(book, 'attachments', { handle: cell.handle, attachments: found });
    }
  }
  function showOutputs(book, cells, dirty) {
    const budget = { bytes: richBudget };
    for (const cell of cells) {
      notify(book, 'output', { handle: cell.handle, ...cellPreview(book, cell, budget),
        running: !!cell.running, success: cell.internalMetadata?.lastRunSuccess, dirty });
    }
  }
  function refreshPreloads(book) {
    showOutputs(book, book.cells.filter(cell => cell.outputs.length), false);
  }
  const delta = data => api.$acceptDocumentAndEditorsDelta(new Envelope(data));
  const byPath = path => path && [...books.values()].find(book => book.path === path && !book.closed);
  const byUri = raw => {
    const uri = URI.revive(raw);
    if (uri.scheme === 'file') return byPath(filePath(uri));
    const address = uri.toString();
    return [...books.values()].find(book => !book.path && !book.closed && book.uri.toString() === address);
  };
  // It has no place yet, so saving asks for one.
  const isDraft = book => !book.path && !book.provided;
  /** Files can have several types. Without a `viewType` it is the usual one. */
  function resolveDocument(uri, viewType) {
    const book = byUri(uri);
    if (book) return book;
    uri = URI.revive(uri);
    if (uri.scheme === 'file') return document(filePath(uri), undefined, viewType);
    return once(uri.toString(), () => uri.scheme === 'untitled' ? unnamed(uri) : load(uri, { viewType }));
  }
  const readAt = uri => uri.scheme === 'file' ? read(filePath(uri)) : providers.read(uri);

  /** The book that opens under a key, also for others who ask meanwhile. */
  async function once(key, start) {
    if (opening.has(key)) return opening.get(key);
    const task = start();
    opening.set(key, task);
    try { return await task; } finally { opening.delete(key); }
  }

  /** A new notebook that has no file yet. */
  async function unnamed(uri) {
    const draft = await drafts.read(uri);
    if (!draft && numberOf(uri) <= nextUntitled) throw new Error('Untitled notebook has been closed');
    const viewType = draft ? draft.viewType : typesOf(uri.path)[0];
    if (!viewType) throw new Error('No contributed notebook type matches ' + providers.title(uri));
    if (!draft) return create({ viewType, uri });
    const serializer = await serializerFor(viewType);
    const book = await register({ uri, serializer, viewType, ...await contents(serializer, undefined, draft) });
    drafts.taken(uri);
    return book;
  }

  /** Read the texts of notebooks for a search. Nothing opens for that. The files that fail are missing. */
  async function readCells(files, token, tell) {
    const rest = files.values();
    const work = async () => {
      for (const { path, viewType } of rest) {
        if (token.isCancellationRequested) return;
        try {
          const serializer = await serializerFor(viewType);
          const { value: { cells } } = await api.$dataToNotebook(serializer.handle, VSBuffer.wrap(await readAt(fileOf(path))), token);
          tell(path, cells.map(cell => ({ markup: cell.cellKind === CellKind.Markup, text: cell.source.replace(/\r\n?/g, '\n'), outputs: textsOf(cell) })));
        } catch (error) {
          console.warn(`Could not search the cells of ${path}. ${error.message}`);
        }
      }
    };
    await Promise.all([work(), work(), work(), work()]);
  }

  /** What a notebook starts with: its file, or what the last session kept of it. */
  async function contents(serializer, saved, draft) {
    // The file can have the same by now.
    const restored = !!draft && !saved?.equals(draft.bytes);
    const { value: data } = await api.$dataToNotebook(serializer.handle, VSBuffer.wrap(restored ? draft.bytes : saved), token);
    // Another program changed the file since. The next save has to ask.
    if (restored && saved && digest(saved) !== draft.base) saved = undefined;
    return { data, saved, restored, base: restored ? draft.base : undefined, draft: draft?.file };
  }
  const status = createNotebookStatus({ api, books, shown: book => editors.shown(book), notify, execute, dispatch, report });
  const editors = createNotebookEditors({ api, books, selection, statusChanged: status.visibility,
    activated(book, left) {
      if (left) runtime.dismiss(left);
      variables.activated(book);
    } });
  const { focus } = editors;
  // Every selected group can show a notebook.
  const syncEditors = async event => books.size
    && editors.sync(event, columns => ext.ExtHostNotebookEditors.$acceptEditorViewColumns(columns));

  async function viewport(book, { view, start, end }) {
    if (!book.attached || !Number.isSafeInteger(start) || !Number.isSafeInteger(end)
        || start < 0 || end < start || end > book.cells.length) return;
    const editor = editors.named(book, view);
    if (editor.viewport?.start === start && editor.viewport?.end === end) return;
    editor.viewport = { start, end };
    await ext.ExtHostNotebookEditors.$acceptEditorPropertiesChanged(editor.id,
      { visibleRanges: { ranges: [editor.viewport] } });
    await syncCells(book);
    status.sync(book);
  }

  /** The keys of the cells on the screen that show their text in an editor. */
  function shownCells(id) {
    const book = bookOf(books, id);
    if (!book?.attached || book.closed) return [];
    const { start, end = 0 } = editors.find(id)?.viewport ?? {}, box = boxOf(book);
    return [...book.cells.slice(start, end), ...box ? [box] : []].filter(cell => cell.cellKind === CellKind.Code)
      .map(cell => cellKey(book, cell));
  }

  function executionState(cell) {
    if (cell?.cellKind !== CellKind.Code) return;
    if (cell.running) return cell.pending ? 'pending' : 'executing';
    const success = cell.internalMetadata?.lastRunSuccess;
    return success == null ? 'idle' : success ? 'succeeded' : 'failed';
  }

  function cellContext(book, cell, focused) {
    const { uri, looks } = book;
    const markup = cell?.cellKind === CellKind.Markup;
    const { editing = false, input = false, output = false, lines = 'inherit' } = looks.get(cell?.handle) ?? {};
    return {
      notebookCellFocused: focused, notebookCellEditable: !!cell && !boxOf(book), notebookCellEditorFocused: focused,
      notebookCellType: cell && (markup ? 'markup' : 'code'), notebookCellMarkdownEditMode: markup && editing,
      // Avoid formatting every URI when none of the menu rules needs it.
      get notebookCellResource() { return cell && CellUri.generate(uri, cell.handle).toString(); },
      notebookCellExecuting: !!cell?.running, notebookCellHasOutputs: !markup && !!cell?.outputs.length,
      notebookCellHasErrorDiagnostics: failures.has(cell),
      notebookCellExecutionState: executionState(cell), notebookCellLineNumbers: lines,
      notebookCellInputIsCollapsed: input, notebookCellOutputIsCollapsed: output,
    };
  }

  function activeContext() {
    const active = editors.active();
    if (!active || active.closed || !active.attached) return;
    const { id, uri, viewType, dirty, selections, input } = active;
    const cells = cellsAbove(active), hasBox = !!boxOf(active);
    const cell = cells[selections[0]?.start];
    const kernel = kernels.get(active.kernel);
    const running = cells.some(c => c.running);
    const cellKeys = target => Object.assign(cellContext(active, target, target === cell),
      { editorLangId: target.language, resourceLangId: target.language });
    return { id, uri, cells, cellKeys, cellRevision: active.cellRevision, menus: hasBox ? interactiveMenus : notebookMenus, keys: {
      activeEditor: input ? INTERACTIVE_WINDOW_EDITOR_ID : hasBox ? REPL_EDITOR_ID : NOTEBOOK_EDITOR_ID, activeEditorIsDirty: dirty, editorIsOpen: true,
      notebookType: viewType, notebookEditable: !hasBox, isCompositeNotebook: hasBox, notebookEditorFocused: true,
      notebookHasRunningCell: running, notebookHasSomethingRunning: running || !!active.execution,
      notebookHasOutputs: cells.some(c => c.outputs.length),
      notebookKernel: kernel?.id ?? '', notebookKernelSelected: !!kernel,
      notebookKernelCount: runtime.matching(active).length,
      notebookMissingKernelExtension: misses(active),
      notebookInterruptibleKernel: !!kernel?.supportsInterrupt, kernelHasVariableProvider: !!kernel?.hasVariableProvider,
      ...cellContext(active, cell, !!cell),
    } };
  }

  // Opening a document for inspection must not create or activate a tab.
  async function document(path, cell, viewType) {
    path = URI.file(await fs.realpath(path).catch(error => {
      if (drafts.has(URI.file(path))) return path;
      throw error;
    })).fsPath;
    return byPath(path) ?? once(path, () => load(URI.file(path), { path, cell, viewType }));
  }

  async function serializerFor(viewType) {
    await Promise.all(['onNotebookSerializer:' + viewType, 'onNotebook:' + viewType, 'onNotebook:*'].map(activate));
    const serializer = serializers.get(viewType);
    if (!serializer) throw new Error('No notebook serializer registered for ' + viewType);
    return serializer;
  }

  function selectors(viewType) {
    const declared = types.find(t => t.type === viewType)?.selector ?? [];
    const registered = serializers.get(viewType)?.registration?.filenamePattern ?? [];
    return [...declared, ...registered].map(s => ({
      include: typeof s === 'string' ? s : s.filenamePattern ?? s.include ?? s.pattern,
      exclude: s.excludeFileNamePattern ?? s.exclude,
    }));
  }

  // A monotonically increasing URI also protects delayed extension requests
  // against accidentally targeting a new draft after the old one closes.
  let nextUntitled = 0;
  const numberOf = uri => +(/^Untitled-(\d+)/.exec(uri?.path)?.[1] ?? NaN);
  async function create({ viewType, content, uri: wanted, dirty = !!content }) {
    if (!viewType || (!types.some(t => t.type === viewType) && !serializers.has(viewType))) {
      throw new Error('Unknown notebook type: ' + viewType);
    }
    const serializer = await serializerFor(viewType);
    const suffix = selectors(viewType).map(s => /\.[a-zA-Z0-9_-]+$/.exec(s.include)?.[0]).find(Boolean) ?? '';
    // A REPL of the last time keeps its address, unless another notebook has it by now.
    const [, before = 0] = /Untitled-(\d+)/.exec(wanted?.path) ?? [];
    nextUntitled = Math.max(nextUntitled, before);
    const uri = wanted && !byUri(wanted) ? wanted
      : URI.from({ scheme: 'untitled', path: 'Untitled-' + ++nextUntitled + suffix, query: viewType });
    const data = content ?? { cells: [], metadata: {} };
    // $tryCreateNotebook uses plain RPC arguments, unlike serializer calls
    // wrapped in SerializableObjectWithBuffers. Revive binary output items.
    for (const cell of data.cells) {
      for (const output of cell.outputs) {
        for (const item of output.items) {
          if (item.valueBytes instanceof VSBuffer) continue;
          const bytes = item.valueBytes.buffer;
          const data = bytes instanceof Uint8Array ? bytes : bytes.type === 'Buffer' ? bytes.data : Object.values(bytes);
          item.valueBytes = VSBuffer.wrap(Buffer.from(data));
        }
      }
    }
    return register({ uri, serializer, viewType, data, dirty });
  }

  async function newNotebook(viewType) {
    const choices = new Map(types.filter(t => creatable(t.type)).map(t => [t.type, t.displayName || t.type]));
    for (const [type, entry] of serializers) if (!choices.has(type) && creatable(type)) choices.set(type, entry.registration?.displayName || type);
    const rows = [...choices].map(([id, label], handle) => ({ id, handle, label, description: id }));
    if (!rows.length) throw new Error('Install a notebook extension to create a notebook.');
    if (!viewType && rows.length > 1) {
      const result = await request({ type: 'pick', title: 'Select Notebook Type', items: rows });
      if (!result.ok || !rows[result.value]) return;
      viewType = rows[result.value].id;
    }
    const book = await create({ viewType: viewType ?? rows[0].id });
    send(display(book));
  }

  /** The types of notebooks that a file name can have, those that open by themselves first. */
  function typesOf(path) {
    const matches = pattern => typeof pattern === 'string' &&
      (matchesGlob(basename(path), pattern) || matchesGlob(path, pattern));
    const all = new Set([...types.map(t => t.type), ...serializers.keys()]);
    const found = [...all].filter(type => selectors(type).some(s => matches(s.include) && !matches(s.exclude)));
    return found.sort((a, b) => isOptional(a) - isOptional(b));
  }

  /** Without a `path`, the notebook isn't on this computer. */
  async function load(uri, { path, cell, copy, viewType: wanted } = {}) {
    const applicable = typesOf(path ?? uri.path);
    const draft = copy ? undefined : await drafts.read(uri);
    const viewType = draft ? draft.viewType : copy && !copy.book.input && (applicable.includes(copy.book.viewType) || !selectors(copy.book.viewType).length)
      ? copy.book.viewType : applicable.includes(wanted) ? wanted : applicable[0];
    if (!viewType) throw new Error('No contributed notebook type matches ' + (path ? basename(path) : providers.title(uri)));
    const serializer = await serializerFor(viewType);
    if (copy && copy.serializer !== serializer) {
      throw new Error('Choose a file matching the current notebook type.');
    }
    const saved = copy?.bytes ?? await readAt(uri).catch(async error => {
      // What was not saved is still there when the file is gone.
      if (!draft || (path ? error.code !== 'ENOENT' : await providers.exists(uri))) throw error;
    });
    const found = await contents(serializer, saved, draft);
    if (copy) await (path ? publishCopy(path, copy) : providers.create(uri, copy));
    const book = await register({ uri, path, provided: !path, serializer, viewType, cell, copy, ...found });
    drafts.taken(uri);
    return book;
  }

  async function register({ uri, path, provided = false, serializer, viewType, data, saved, base, cell, copy, dirty = false, input, scratch, name, draft, restored }) {
    const book = {
      id: randomUUID(), uri, path, provided, serializer, viewType, saved, base, draft, renderers: new Map(), retired: new Map(), picks: new Map(),
      versionId: 1, revision: 0, cellRevision: 0, dirty, lasting: dirty, metadata: data.metadata, nextHandle: data.cells.length,
      cells: data.cells.map((cell, handle) => ({ ...cell, handle, version: 1 })), input, name,
    };
    if (scratch) makeScratch(book);
    const { cells, metadata, versionId } = book;
    const index = Math.max(0, Math.min(cell ?? 0, cells.length - 1));
    const ranges = selection(book, copy?.selections);
    firstEditor(book, ranges.length ? ranges : single(book, index));
    const models = cells.map(c => toModel(book, c));
    await delta({
      addedDocuments: [{ uri, versionId, viewType, metadata: dirty ? {} : metadata, cells: dirty ? [] : models }],
      addedEditors: describeEditors(book),
    });
    books.set(book.id, book);
    if (dirty) {
      // Code OSS creates the empty model first. The caller's NotebookData
      // then arrives as a dirty reset, observable by change listeners.
      await documents.$acceptDirtyStateChanged(uri, true);
      const rawEvents = [{ kind: Change.ModelChange, changes: [[0, 0, models]] }];
      await documents.$acceptModelChanged(uri, new Envelope({ rawEvents, versionId: ++book.versionId }), true, metadata);
    }
    if (!dirty && !restored) metadataSteps.keep(book);
    if (restored) {
      book.dirty = book.lasting = true;
      await documents.$acceptDirtyStateChanged(uri, true);
    }
    const matching = runtime.matching(book);
    const controller = matching[0]?.[1];
    if (matching.length === 1 && controller.preloads?.length) {
      book.kernel = matching[0][0];
      await controllers.$acceptNotebookAssociation(book.kernel, book.uri, true);
    }
    book.language = cells.find(c => c.cellKind === CellKind.Code)?.language ?? controller?.supportedLanguages?.[0] ?? 'plaintext';
    if (copy) {
      await documents.$acceptModelSaved(book.uri);
      // Deserialization, model registration and save listeners can all race
      // further edits or an external replacement of the destination.
      const intact = await readAt(uri).then(data => data.equals(saved), () => false);
      const source = { id: copy.book.id, revision: copy.revision,
        unchanged: intact && copy.book.versionId === copy.versionId && !copy.book.closed };
      const opened = display(book, { source, cell: index });
      if (copy.acknowledge) {
        if (!(await request(opened)).ok) throw new Error('Could not replace the source notebook');
      } else send(opened);
    }
    return book;
  }

  function display(book, options) {
    const { id, viewType, language, draft } = book, path = placeOf(book);
    if (book.attached) return { type: 'notebook', event: { id, op: 'reveal', ...options } };
    book.attached = true;
    // From here on the workbench looks after the file.
    book.draft = undefined;
    runtime.restore(book);
    dispatch(syncCells(book));
    const budget = { bytes: richBudget };
    return { type: 'notebook', event: { id, op: 'opened', path, viewType, language, kernel: runtime.snapshot(book), selections: book.selections, ...options,
      ...(!path && { untitledUri: book.uri.toString(), title: book.provided ? providers.title(book.uri) : book.uri.path, provided: book.provided || undefined }),
      ...(boxOf(book) && interactive.describe(book)),
      dirty: book.dirty, draft, revision: book.revision, nextHandle: book.nextHandle, address: cellAddress(book),
      cells: cellsAbove(book).map(cell => describe(book, cell, budget)) } };
  }

  async function open({ path, cell, reopen, page, selections, viewType }) {
    const address = drafts.addressAt(path) ?? (isAddress(path) ? path : undefined), kept = !address && await interactive.keptAt(path);
    const book = address ? await resolveDocument(URI.parse(address), viewType) : kept ? await interactive.recall(kept) : await document(path, cell, viewType);
    const requested = selection(book, selections);
    if (!book.attached && (requested.length || cell != null)) {
      await acceptSelections(book, requested.length ? requested : single(book, cell));
    }
    send(display(book, { reopen, page, cell, selections: book.attached ? requested : book.selections }));
  }

  function single(book, index) {
    const start = Number.isSafeInteger(index) ? Math.max(0, Math.min(index, book.cells.length - 1)) : 0;
    return [{ start, end: Math.min(start + 1, book.cells.length) }];
  }

  async function acceptSelections(book, selections, editor = book.front) {
    const old = editor.selections;
    if (!selections.length || (old.length === selections.length &&
      selections.every(({ start, end }, i) => start === old[i].start && end === old[i].end))) return;
    editor.selections = selections;
    await ext.ExtHostNotebookEditors.$acceptEditorPropertiesChanged(editor.id, { selections: { selections } });
    menusChanged();
  }

  function selection(book, ranges) {
    if (!Array.isArray(ranges)) return [];
    const bound = index => Math.max(0, Math.min(index, book.cells.length));
    return ranges.filter(range => Number.isSafeInteger(range?.start) && Number.isSafeInteger(range?.end))
      .map(({ start, end }) => ({ start: bound(start), end: bound(Math.max(start, end)) }));
  }

  async function show(uri, viewType, options = {}) {
    const book = await resolveDocument(uri, viewType);
    if (viewType === REPL && !book.attached) await interactive.asRepl(book, options.label);
    const selections = selection(book, options.selections);
    if (!book.attached) await acceptSelections(book, selections);
    // Native sends a tab snapshot before acknowledgement. Wait for it to
    // populate the actual column, including Beside and reused editors.
    const attached = book.attached;
    const result = await request(display(book, {
      column: targetColumn(options.position), preserveFocus: !!options.preserveFocus, cell: selections[0]?.start,
      background: !!options.background,
      ...(selections.length && { selections }),
    }));
    if (book.closed || !result.ok) {
      if (!attached) book.attached = false;
      throw new Error('Could not show notebook editor');
    }
    const editor = editors.named(book, result.value?.view);
    await acceptSelections(book, selections, editor);
    return editor.id;
  }

  /** The commands that open something give their options alone or with the column. */
  async function openAt(uri, viewType, options) {
    const [position, opts] = Array.isArray(options) ? options : [options?.position, options];
    await show(uri, viewType, { ...opts, position });
  }

  async function saveUntitled(book) {
    if (!book || book.closed || !isDraft(book) || book.prompting || book.saving) return;
    book.prompting = true;
    try {
      if (!book.attached) await show(book.uri, book.viewType, { preserveFocus: true });
      const provider = saveTarget(book);
      if (!provider) return;
      const { ok, value } = await saveAsPrompt(provider.target);
      if (!ok || book.closed || !value?.path || value.action?.id !== book.id || value.action.path !== value.path) return;
      if (await provider.save(value.action)) return fileOf(value.path);
    } finally { book.prompting = false; }
  }

  /** Formatters and extensions can still change cells before a save. */
  async function participate(book, reason) {
    await formatting.beforeSave(book, reason);
    let timer;
    const late = new Promise(resolve => { timer = setTimeout(resolve, 5000, 'late'); });
    const done = ext.ExtHostNotebookDocumentSaveParticipant.$participateInSave(book.uri, reason, token);
    try {
      if (await Promise.race([done, late]) === 'late') report(new Error('Aborted onWillSaveNotebookDocument-event after 5000ms'));
      await Promise.race([book.pendingEdit, late]);
    } catch (error) { report(error); } finally { clearTimeout(timer); }
  }

  /** What the file of a notebook would get. */
  async function serialize(book, { handle, options }) {
    const data = {
      // The indentation of the file is transient, but files keep theirs.
      metadata: { ...clean(book.metadata, options.transientDocumentMetadata),
        ...(book.metadata?.indentAmount && typeof book.metadata.indentAmount === 'string'
          && { indentAmount: book.metadata.indentAmount }) },
      cells: book.cells.map(cell => ({
        ...cell, metadata: clean(cell.metadata, options.transientCellMetadata),
        outputs: options.transientOutputs ? [] : cell.outputs,
      })),
    };
    return Buffer.from((await api.$notebookToData(handle, new Envelope(data), token)).buffer);
  }

  /** Go back to what the file has, and forget what is not saved. */
  async function revert(book) {
    if (isDraft(book) || book.saving || book.preparing) throw new Error('A notebook save is already in progress');
    if (!await takeOver(book, await readAt(book.uri))) throw new Error('Could not change the notebook. Try again when no cell runs.');
  }

  /** Follow what another program has written. Nothing of the notebook gets lost,
   * so the workbench asks again later if something is not saved or a cell runs. */
  async function follow(book) {
    const isBusy = () => book.dirty || book.saving || book.preparing || book.pendingEdit || book.cells.some(cell => cell.running);
    // The other program may still be writing.
    await delay(100, undefined, { ref: false });
    const bytes = await readAt(book.uri);
    if (book.closed || book.saved?.equals(bytes)) return;
    if (isBusy() || !await takeOver(book, bytes)) notify(book, 'behind');
  }

  async function takeOver(book, bytes) {
    const { value: data } = await api.$dataToNotebook(book.serializer.handle, VSBuffer.wrap(bytes), token);
    const { edits, outputs } = editsTo(book, data, clean);
    if (edits.length && !await applyEdits(edits.map(cellEdit => ({ resource: book.uri, cellEdit })), true)) return false;
    if (outputs.length) await cells.changeOutputs(book, outputs);
    book.saved = bytes;
    book.base = undefined;
    await cleaned(book);
    notify(book, 'reverted', { revision: book.revision });
    return true;
  }

  async function save(book, target, { overwrite, reason, raw } = {}) {
    if (isDraft(book) && !target) throw new Error('An untitled notebook needs a destination');
    if (book.saving || book.preparing) throw new Error('A notebook save is already in progress');
    book.preparing = true;
    try { if (!raw) await participate(book, reasons.get(reason) ?? SaveReason.EXPLICIT); } finally { book.preparing = false; }
    if (book.closed) throw new Error('Notebook closed during save');
    if (book.pendingEdit) throw new Error('Notebook edits are in progress');
    book.saving = true;
    // Only user edits increment revision. Kernel updates increment versionId
    // as well, including updates that arrive while the serializer is running.
    const { versionId, revision } = book;
    try {
      // The cells of an interactive window become a notebook of the kind that the file name asks for.
      const [type] = book.input && target ? typesOf(target.path) : [];
      const serializer = type ? await serializerFor(type) : book.serializer;
      if (serializer.handle == null) throw new Error('No notebook type matches ' + basename(target?.path ?? book.uri.path));
      const bytes = await serialize(book, serializer);
      if (target) {
        const { path, cell } = target, uri = fileOf(path), here = !isAddress(path);
        if (bytes.length > limit) throw new Error('Serialized notebook exceeds 64 MiB');
        if (here ? byPath(path) : byUri(uri) || opening.has(uri.toString()) || opening.has(path)) throw new Error('The destination notebook is already open.');
        const task = load(uri, { path: here ? path : undefined, cell, copy: { book, serializer, bytes, versionId, revision, selections: target.selections, acknowledge: target.acknowledge } });
        opening.set(path, task);
        try { await task; } finally { opening.delete(path); }
        return;
      }
      await (book.provided ? providers.write(book, bytes, overwrite) : persist(book, bytes, overwrite));
      if (book.versionId === versionId) {
        await cleaned(book);
      }
      await documents.$acceptModelSaved(book.uri);
      return { clean: !book.dirty, revision };
    } finally { book.saving = false; menusChanged(); }
  }

  function cleaned(book) {
    book.dirty = book.lasting = false;
    metadataSteps.keep(book);
    return documents.$acceptDirtyStateChanged(book.uri, false);
  }

  // Undo in the workbench does not bring back outputs, so they are lasting.
  async function changeModel(book, rawEvents, dirty = true, lasting = false, metadata) {
    book.dirty ||= dirty;
    interactive.changed(book);
    comparisons.touched(book);
    failures.changed(book);
    book.lasting ||= dirty && lasting;
    surface(book);
    await documents.$acceptModelChanged(book.uri,
      new Envelope({ rawEvents, versionId: ++book.versionId }), book.dirty, metadata);
  }

  /** A notebook with changes doesn't stay unseen: it opens behind the others. */
  function surface(book) {
    const isHidden = () => book.dirty && !book.attached && !book.closed && !boxOf(book);
    if (book.surfacing || !isHidden()) return;
    book.surfacing = setTimeout(() => {
      book.surfacing = undefined;
      if (isHidden()) dispatch(show(book.uri, book.viewType, { background: true, preserveFocus: true }));
    }, 100);
    book.surfacing.unref();
  }

  async function edit(book, event) {
    const index = book.cells.findIndex(c => c.handle === event.handle);
    if (index === -1) throw new Error('Unknown notebook cell');
    const cell = book.cells[index];
    // The box counts on its own.
    if (cell !== boxOf(book)) book.revision++;
    const model = toModel(book, cell);
    const next = event.text.replace(/\r\n|\r|\n/g, model.eol);
    const changes = [change(cell.source, next)];
    cell.source = next;
    cell.version = event.version ?? cell.version + 1;
    failures.clear(cell);
    if (book.attached) putCell(book, cell);
    await ext.ExtHostDocuments.$acceptModelChanged(model.uri,
      { versionId: cell.version, changes, eol: model.eol }, true);
    await changeModel(book, [{ kind: Change.ChangeCellContent, index }]);
    status.update(book, cell);
    tellPictures(book, [cell]);
  }

  function batch(book, event) {
    const wanted = new Set(event.handles ?? [event.handle]);
    const targets = [];
    for (const [index, cell] of book.cells.entries()) {
      if (wanted.delete(cell.handle)) targets.push({ index, cell });
    }
    if (wanted.size || !targets.length) throw new Error('Unknown notebook cell');
    return targets;
  }

  function cancel(book, cells) {
    const running = cells.filter(cell => cell.running).map(cell => cell.handle);
    if (running.length && book.kernel != null) dispatch(controllers.$cancelCells(book.kernel, book.uri, running));
  }

  // Who starts cells with a command waits until they ran.
  const runs = new Set();
  function run(book, event) {
    const task = start(book, event);
    runs.add(task);
    const end = () => runs.delete(task);
    task.then(end, end);
    return task;
  }

  async function start(book, event) {
    await book.pendingEdit;
    if (book.closed) return;
    let targets = batch(book, event).filter(({cell}) => cell.cellKind === CellKind.Code);
    if (!targets.length) throw new Error('Select a code cell to run');
    const revision = book.revision;
    const isFree = () => !book.closed && !book.execution && !book.pendingEdit
      && targets.every(({ cell, index }) => !cell.running && book.cells[index] === cell);
    // More cells can come above a box meanwhile.
    const current = () => isFree() && (!!boxOf(book) || book.revision === revision);
    if (!current()) return;
    const languages = [...new Set(targets.map(({ cell }) => cell.language))];
    const selected = await runtime.select(book, {}, current, true, languages);
    if (!current() || selected == null) return;
    // The kernel leaves out the cells in languages that it doesn't have.
    const known = kernels.get(selected).supportedLanguages;
    if (known?.length) targets = targets.filter(({ cell }) => known.includes(cell.language));
    if (!targets.length) return;
    await formatting.beforeRun(book, targets.map(({ cell }) => cell));
    if (isFree() && book.kernel === selected && kernels.has(selected)) {
      await controllers.$executeCells(selected, book.uri, targets.map(({ cell }) => cell.handle));
    }
  }

  // A kernel may start or complete hundreds of cells in one batch. Publish
  // its first state immediately, then coalesce further row changes per frame.
  const hasCellMenus = () => extensions.some(ext => [notebookMenus, interactiveMenus].some(({ cell }) => ext.contributes?.menus?.[cell]?.length));
  let scheduled, pendingMenus = false;
  function executionMenusChanged() {
    if (!hasCellMenus()) return menusChanged();
    if (scheduled) {
      pendingMenus = true;
      return;
    }
    scheduled = setTimeout(() => {
      scheduled = undefined;
      if (pendingMenus) executionMenusChanged();
    }, 16).unref();
    pendingMenus = false;
    menusChanged();
  }

  function executionUpdate({ book, cell }, updates) {
    if (book.closed || !book.cells.includes(cell)) return;
    const rawEvents = [];
    const changed = new Set();
    for (const update of updates) {
      if (update.editType === Update.Output) {
        const target = book.cells.find(c => c.handle === update.cellHandle);
        if (!target) continue;
        const hadOutputs = target.outputs.length > 0;
        const added = update.outputs.map(output => ({ ...output, items: joinStreams(output.items) }));
        target.outputs = update.append ? target.outputs.concat(added) : added;
        if (hadOutputs !== (target.outputs.length > 0)) book.cellRevision++;
        changed.add(target);
      } else if (update.editType === Update.OutputItems) {
        const output = cell.outputs.find(o => o.outputId === update.outputId);
        if (!output) continue;
        output.items = joinStreams(update.append ? output.items.concat(update.items) : update.items);
        changed.add(cell);
      } else {
        if (update.editType === Update.ExecutionState && cell.pending) {
          cell.pending = false;
          book.cellRevision++;
        }
        const { editType, ...metadata } = update;
        cell.internalMetadata = { ...cell.internalMetadata, ...metadata };
        rawEvents.push({ kind: Change.ChangeCellInternalMetadata, index: book.cells.indexOf(cell),
          internalMetadata: cell.internalMetadata });
      }
    }
    for (const target of changed) {
      rawEvents.push({ kind: Change.Output, index: book.cells.indexOf(target), outputs: target.outputs });
    }
    const dirty = !book.serializer.options.transientOutputs;
    if (rawEvents.length) changeModel(book, rawEvents, dirty, true).catch(report);
    executionMenusChanged();
    const updated = new Set([...changed, cell]);
    for (const target of updated) status.update(book, target);
    for (const target of updated) notify(book, 'output', {
      handle: target.handle, ...cellPreview(book, target, undefined, changed.has(target)), running: !!target.running,
      success: target.internalMetadata?.lastRunSuccess, dirty,
    });
  }

  async function close(book) {
    book.closed = true;
    symbols.forget(book);
    runtime.close(book);
    variables.closed(book);
    values.clear(book);
    failures.changed(book);
    status.sync(book);
    await editors.hide(book);
    if (book.kernel != null) await controllers.$acceptNotebookAssociation(book.kernel, book.uri, false);
    for (const [key, value] of executions) if (value.book === book) executions.delete(key);
    books.delete(book.id);
    comparisons.touched(book);
    await syncCells(book);
    await interactive.closed(book);
    await delta({ removedEditors: [...book.editors.keys()], removedDocuments: [book.uri] });
  }

  /** The file has another name. The cells stay, with all that Undo can take back. */
  async function move(book, uri) {
    const { viewType, kernel } = book, old = book.uri;
    values.clear(book);
    book.uri = uri;
    if (book.path) book.path = uri.fsPath;
    forgetKeys(book);
    const back = await editors.hide(book);
    if (kernel != null) await controllers.$acceptNotebookAssociation(kernel, old, false);
    await delta({ removedEditors: [...book.editors.keys()], removedDocuments: [old] });
    const { versionId, metadata, cells, dirty } = book;
    await delta({
      addedDocuments: [{ uri, versionId, viewType, metadata, cells: cells.map(cell => toModel(book, cell)) }],
      addedEditors: describeEditors(book),
    });
    if (dirty) await documents.$acceptDirtyStateChanged(uri, true);
    if (kernel != null) await controllers.$acceptNotebookAssociation(kernel, uri, true);
    await syncCells(book);
    await back();
    status.sync(book, true);
    comparisons.touched(book);
    menusChanged();
    notify(book, 'moved', { address: cellAddress(book), ...(book.provided && { uri: uri.toString(), title: providers.title(uri), path: placeOf(book) }) });
  }

  function startMove(book, uri) {
    // The workbench and the files over there can both tell of a new name.
    const moving = Promise.resolve(book.moving).then(() => book.uri.toString() === uri.toString() ? undefined : move(book, uri)).catch(report);
    book.moving = moving.then(() => { if (book.moving === moving) book.moving = undefined; });
    return moving;
  }
  providers.follow(books, {
    moved: startMove,
    // What is not saved stays, and saving makes the file again.
    gone(book) {
      if (!book.attached || book.dirty) return;
      for (const view of [...book.editors.keys()]) closeTab('notebook:' + view).catch(report);
    },
  });

  function saveTarget(book) {
    if (!book?.attached) return;
    const { id, revision, versionId } = book;
    return {
      target: { kind: 'notebook', path: placeOf(book), id, revision },
      async save(action) {
        try {
          if (book.closed || books.get(id) !== book || book.versionId !== versionId) {
            throw new Error('Notebook changed before save');
          }
          if (action) {
            await save(book, { ...action, acknowledge: true });
            return true;
          }
          const result = await save(book);
          notify(book, 'saved', result);
          return result.clean;
        } catch (error) {
          if (action && !book.closed) notify(book, 'failed', { message: error.message });
          else throw error;
          return false;
        }
      },
    };
  }

  function cellDocument(uri) {
    if (uri.scheme === Schemas.vscodeInteractiveInput) return interactive.inputAt(uri)?.input;
    if (uri.scheme !== CellUri.scheme) return;
    const cell = CellUri.parse(uri);
    if (!cell) return;
    const book = byUri(cell.notebook);
    if (!book || book.closed || CellUri.generate(book.uri, cell.handle).toString() !== uri.toString()) return;
    return book.cells.find(c => c.handle === cell.handle);
  }

  /** Opens the notebook of a cell, if it is in no tab yet. */
  async function openCell(uri, options) {
    const { notebook = interactive.inputAt(uri)?.uri, handle } = CellUri.parse(uri) ?? {};
    if (!notebook) throw new Error('Not a notebook cell');
    const book = await resolveDocument(notebook);
    const index = handle == null ? undefined : book.cells.findIndex(cell => cell.handle === handle);
    if (index === -1) throw new Error('The notebook cell is gone');
    if (!book.attached) await show(book.uri, book.viewType, { ...options, selections: single(book, index) });
    return { book, index };
  }

  /** Show a place in a cell, also of a notebook that is not open. */
  async function showCell(uri, options) {
    const { startLineNumber, startColumn } = options.selection;
    const { book, index } = await openCell(uri, options);
    const path = cellKey(book, book.cells[index] ?? book.input);
    const { ok } = await request({ type: 'open', path, column: targetColumn(options.position), preview: !options.pinned });
    if (!ok) throw new Error('Could not show the notebook cell');
    const at = { line: startLineNumber - 1, character: startColumn - 1 };
    send({ type: 'selection', path, anchor: at, activePosition: at });
  }

  /** An extension changes the language of a cell. */
  async function setCellLanguage(uri, language) {
    const box = interactive.inputAt(uri);
    if (box) return interactive.setLanguage(box, language);
    const { notebook, handle } = CellUri.parse(uri);
    const book = byUri(notebook);
    await cells.language(book, { handle, language });
    await syncCells(book);
  }

  /** The editor doesn't count the box as a cell. */
  async function arrange(book, event) {
    await cells.arrange(book, book.repl ? { ...event, order: [...event.order, boxOf(book).handle] } : event);
    if (event.cells.length) interactive.grew(book);
    tellPictures(book);
    await syncCells(book);
    status.sync(book);
  }

  const metadataSteps = createMetadata({ changeModel, notify, status, clean });
  const cells = cellChanges({ batch, cancel, changeModel, toModel, renderers, showOutputs, menusChanged });
  const texts = createTextChanges({ ...features, byUri, cellDocument, request, edit });
  const editCells = notebookEdits({ status, metadataSteps, byUri, send, request, cancel, surface, selection, single, acceptSelections, documents, clean, toModel, describe, renderers, richBudget });
  const settled = () => Promise.all([...books.values()].map(book => book.moving));
  const applyEdits = (edits, still) => settled().then(() => editCells(edits, still)).finally(async () => {
    for (const book of new Set(edits.map(({ resource }) => resource && byUri(resource)))) if (book) comparisons.touched(book);
    for (const book of books.values()) {
      interactive.changed(book);
      tellPictures(book);
      if (edits.some(({ cellEdit, resource }) => cellEdit?.cells?.length && byUri(resource) === book)) interactive.grew(book);
      if (book.attached) await syncCells(book);
    }
    menusChanged();
  });
  const comparisons = createComparisons({ api, serializerFor, typesOf, byUri, read: readAt, document: resolveDocument, show, outputs, applyEdits, changeMetadata: (book, next) => metadataSteps.change(book, next), clean, send });
  const formatting = createNotebookFormatting({ features, configuration, activate, send, texts });
  const symbols = createNotebookSymbols({ symbols: features.symbols, about: formatting.about, notify });
  const indent = createNotebookIndentation({ configuration, request, saveSetting, texts, about: formatting.about });

  /** What the menu of an output does. The workbench has the text of an
   * output only as far as it is shown. */
  async function outputAction(book, { handle, output, action, view: name }) {
    const cell = book.cells.find(cell => cell.handle === handle);
    if (!cell) return;
    const view = editors.named(book, name).id;
    const reply = fields => fields && notify(book, 'outputData', { action, ...fields });
    if (action === 'open') return reply({ text: outputs.whole(book, cell, view, output) ?? '' });
    if (action === 'copyAll') return reply(outputs.copyAll(book, cell, view));
    const group = outputs.find(cell, output);
    if (!group) return;
    if (action === 'copy') return reply(outputs.copy(book, cell, view, group));
    if (action === 'save') return reply(outputs.image(book, cell, view, group));
    if (action === 'preview') return reply({ part: outputs.alone(book, cell, view, group, { bytes: richBudget }) });
    if (action !== 'pick') return;
    const { ways, current } = outputs.ways(book, cell, view, group);
    const items = ways.map((way, i) => ({ handle: i, label: way.mime, picked: way === current,
      description: way === current ? say('Currently Active') : undefined,
      detail: way.missing ? say('renderer not available') : way.name ?? say('Built-in') }));
    if (ways.some(way => way.missing && ofJupyter.has(way.mime))) {
      items.push({ handle: ways.length, label: say('Install additional renderers from the marketplace') });
    }
    const result = await request({ type: 'pick', placeholder: say('Select mimetype to render for current output'), items });
    if (result.ok && result.value === ways.length) return void execute('workbench.extensions.search', ['@id:ms-toolsai.jupyter']);
    const way = ways[result.value], now = outputs.find(cell, group.id);
    if (!result.ok || !way || way === current || book.closed || !book.cells.includes(cell) || !now) return;
    if (!book.editors.has(view)) return;
    notify(book, 'presented', { view, handle, part: outputs.pick(book, cell, view, now, way, { bytes: richBudget }) });
  }

  async function saveOrder() {
    const { ok, value } = await request({ type: 'pick', placeholder: say('Settings file to save in'),
      items: [say('User Settings'), say('Workspace Settings')].map((label, handle) => ({ handle, label })) });
    const targets = [ConfigurationTarget.USER, ConfigurationTarget.WORKSPACE];
    if (ok && targets[value]) await saveSetting(targets[value], 'notebook.displayOrder', outputs.order());
  }

  return {
    /** Extensions that came later. */
    add(list) {
      types.push(...list.flatMap(e => e.contributes?.notebooks ?? []));
      if (!renderers.add(list)) return;
      for (const book of books.values()) if (book.attached) refreshPreloads(book);
    },
    types, outputFile: renderers.file,
    typesOf: path => typesOf(path).map(viewType => ({ viewType, optional: isOptional(viewType),
      displayName: types.find(({ type }) => type === viewType)?.displayName })),
    /** The type of the notebook in an editor. */
    typeOf(path) {
      const book = isAddress(path) ? byUri(fileOf(path)) : byPath(path);
      return book?.attached ? book.viewType : undefined;
    },
    openFile: (path, options, viewType) => openAt(fileOf(path), viewType, options), openAt,
    settingsChanged() {
      if (outputs.reorder()) drawAgain();
      variables.settingsChanged();
      failures.settingsChanged();
      if (setting('notebook.inlineValues') === 'off') for (const book of books.values()) values.clear(book);
    },
    readerChanged(on) { if (outputs.reorder(on)) drawAgain(); },
    syncEditors, saveTarget: path => saveTarget(byPath(path)), activeContext,
    commands: new Map([...runtime.commands, ['_interactive.open', interactive.reveal],
      ['_executeDataToNotebook', async (type, bytes) => api.$dataToNotebook((await serializerFor(type)).handle, bytes, token)],
      ['_executeNotebookToData', async (type, data) => api.$notebookToData((await serializerFor(type)).handle, data, token)],
      ['notebook.openVariablesView', () => variables.isKnown() ? execute('workbench.notebook.variables.focus', []) : runtime.variables(editors.active())],
      ['notebook.clearAllInlineValues', () => { if (editors.active()) values.clear(editors.active()); }]]),
    ...cellCommands({ active: editors.active, byUri, run, cancel, show, notify, request }),
    /** Do something and wait for the cells that it starts. */
    async withRuns(act) {
      const before = new Set(runs);
      const result = await act();
      await Promise.allSettled([...runs].filter(run => !before.has(run)));
      return result;
    },
    untitled: uri => uri.scheme === 'untitled' && !!byUri(uri),
    /** The notebook that an extension keeps under an address. */
    providedTarget: uri => {
      const book = byUri(uri);
      return book?.provided ? saveTarget(book) : undefined;
    },
    /** Whether an address that is no file opens as a notebook. */
    fits: async (raw, viewType) => {
      const uri = URI.revive(raw);
      return !!byUri(uri) || !uri.fragment && typesOf(uri.path).some(type => !viewType || type === viewType) && (uri.scheme === 'untitled' || await files().canHandleResource(uri));
    },
    saveUntitled: uri => saveUntitled(byUri(uri)),
    async saveUntitledAll() {
      for (const book of [...books.values()]) {
        if (isDraft(book) && book.dirty && !book.closed && !await saveUntitled(book)) return false;
      }
      return true;
    },
    shutdown() { runtime.dismiss(); status.shutdown(); interactive.shutdown(); variables.shutdown(); },
    readCells, cellDocument, shownCells, showCell, openCell, setCellLanguage, cellText: uri => cellDocument(uri)?.source,
    dirtyTargets: () => [...books.values()].filter(b => !isDraft(b) && b.attached && b.dirty).map(saveTarget),
    contentProviders() {
      // Manifest-only entries must be visible before serializer activation.
      const entries = new Map();
      for (const { type, displayName, selector } of types) {
        if (!type || !Array.isArray(selector)) continue;
        const filenamePattern = selector.flatMap(({ filenamePattern: include, excludeFileNamePattern: exclude }) =>
          typeof include === 'string' ? [exclude ? { include, exclude } : include] : []);
        entries.set(type, { displayName: displayName ?? type, filenamePattern });
      }
      for (const [type, { registration }] of serializers) {
        if (registration) entries.set(type, registration);
      }
      return [...entries].map(([viewType, { displayName, filenamePattern }]) => {
        const { transientOutputs = false, transientCellMetadata = {}, transientDocumentMetadata = {} } =
          serializers.get(viewType)?.options ?? {};
        return { viewType, displayName, filenamePattern,
          options: { transientOutputs, transientCellMetadata, transientDocumentMetadata } };
      });
    },
    applyEdits,
    /** The names of files that can be notebooks. */
    patterns: () => Object.fromEntries(types.filter(({ type }) => type && creatable(type)).flatMap(({ type }) =>
      selectors(type).filter(({ include }) => typeof include === 'string').map(({ include }) => [include, type]))),
    async handle(event) {
      if (event.op === 'new') return dispatch(newNotebook(event.viewType));
      if (event.op === 'open') {
        return dispatch(open(event).catch(error => {
          if (!event.page) throw error;
          send({ type: 'noEditor', path: event.path, error: error.message });
        }));
      }
      if (event.op === 'saveOrder') return dispatch(saveOrder());
      if (event.op.startsWith('variable') && event.op !== 'variables') return dispatch(variables.handle(event));
      if (event.op === 'compare' || event.op === 'revert') return dispatch(comparisons[event.op](event));
      if (event.op === 'forget') return comparisons.forget(event);
      if (event.op === 'drafts') {
        for (const { uri } of event.files) nextUntitled = Math.max(nextUntitled, /^untitled:Untitled-(\d+)/.exec(uri)?.[1] ?? 0);
        return drafts.found(event.files);
      }
      if (event.op === 'forgetDraft') return drafts.taken(event.uri);
      const book = books.get(event.id);
      if (event.op === 'focus') return focus(book);
      if (!book) return;
      if (event.op === 'move') return startMove(book, fileOf(event.path));
      if (book.moving) await book.moving;
      switch (event.op) {
        case 'rendererReady': case 'rendererFailed': case 'rendererMessage': case 'rendererDisabled': case 'kernelMessage':
          return dispatch(renderers.receive(book, event));
        case 'viewport': return viewport(book, event);
        case 'statusClick': return status.click(book, event);
        case 'output': return dispatch(outputAction(book, event));
        case 'select':
          return acceptSelections(book, Array.isArray(event.selections)
            ? selection(book, event.selections) : single(book, event.index ?? 0), editors.named(book, event.view));
        case 'editor':
          outputs.copyLooks(book, event.view, event.like);
          return editors.opened(book, event);
        case 'editorGone': return editors.left(book, event.view);
        case 'text': return (event.handle === book.input?.handle ? interactive.edit : edit)(book, event);
        case 'clean':
          if (book.lasting || book.saving || book.revision !== event.revision) return;
          return metadataSteps.isKept(book) ? cleaned(book) : notify(book, 'dirty');
        case 'selectKernel': return dispatch(runtime.select(book));
        case 'variables': return dispatch(runtime.variables(book));
        case 'clearValues': return values.clear(book);
        case 'interrupt': return dispatch(runtime.interrupt(book));
        case 'run': return dispatch(run(book, event));
        case 'format': return dispatch(formatting.format(book));
        case 'symbols': return dispatch(symbols.ask(book, event));
        case 'indent': return dispatch(indent(book, event.command));
        case 'cancel':
          return cancel(book, batch(book, event).map(({ cell }) => cell));
        case 'arrange':
          return arrange(book, event);
        case 'language':
          await cells.language(book, event);
          return syncCells(book);
        case 'metadata':
          await metadataSteps.replay(book, event);
          return tellPictures(book);
        case 'clearOutputs':
          values.clear(book, batch(book, event).map(({ cell }) => cell));
          return cells.clearOutputs(book, event);
        case 'copy': case 'look': return cells[event.op](book, event);
        case 'saveAs':
          return dispatch(save(book, event).catch(error => notify(book, 'failed', { message: error.message })));
        case 'save':
          return dispatch(save(book, undefined, event).then(result => notify(book, 'saved', result),
            error => notify(book, 'failed', { message: error.message, newer: !!error.newer })));
        case 'reload':
          return dispatch(revert(book).catch(error => notify(book, 'failed', { message: error.message })));
        case 'follow': return dispatch(follow(book).catch(error => console.warn(`Could not read ${book.uri.path} again. ${error.message}`)));
        case 'contents':
          return dispatch(serialize(book, book.serializer).then(
            bytes => notify(book, 'contents', { text: bytes.toString(), other: event.other }),
            error => notify(book, 'failed', { message: error.message })));
        case 'draft': return dispatch(drafts.write(book, event));
        case 'formulas': {
          book.macros ??= new Map();
          const macros = setting('markdown.math.macros');
          return send({ type: 'formulas', id: event.request, formulas: readFormulas(event.formulas, { macros, globals: book.macros }),
            ...event.diagrams && { diagrams: drawDiagrams(event.diagrams.texts, event.diagrams.look) } });
        }
        case 'close': return close(book);
      }
    },
    services: {
      MainThreadNotebookRenderers: renderers.service,
      MainThreadNotebook: {
        ...status.service,
        $registerNotebookSerializer(handle, _extension, type, options, registration) {
          serializers.set(type, { handle, options, registration });
        },
        $unregisterNotebookSerializer(handle) {
          for (const [type, serializer] of serializers) if (serializer.handle === handle) serializers.delete(type);
        },
      },
      MainThreadNotebookDocuments: {
        async $tryCreateNotebook(options) {
          const book = await create(options);
          surface(book);
          return book.uri;
        },
        async $tryOpenNotebook(uri) { return (await resolveDocument(uri)).uri; },
        async $trySaveNotebook(uri) {
          const book = byUri(uri);
          if (!book) return false;
          if (isDraft(book)) return !!(await saveUntitled(book));
          const result = await save(book);
          notify(book, 'saved', result);
          return result.clean;
        },
      },
      MainThreadNotebookEditors: {
        $tryShowNotebookDocument: show,
        async $trySetSelections(id, ranges) {
          const book = bookOf(books, id), editor = editors.find(id);
          if (!editor || !book.attached) return;
          const selections = selection(book, ranges);
          if (!selections.length) return;
          notify(book, 'position', { view: id, cell: selections[0].start, select: true, selections });
          // Assignment changes the local API before this call. A clamped
          // selection still needs an acknowledgement when it equals the old one.
          editor.selections = selections;
          menusChanged();
          await ext.ExtHostNotebookEditors.$acceptEditorPropertiesChanged(id, { selections: { selections } });
        },
        $tryRevealRange(id, range, place) {
          const book = bookOf(books, id);
          if (!book?.attached) return;
          const [target] = selection(book, [range]);
          if (target) notify(book, 'position', { view: id, cell: target.start, select: false, place: place || undefined });
        },
      },
      MainThreadNotebookKernels: {
        ...runtime.service,
        $postMessage: renderers.postKernelMessage,
        $createExecution(handle, _controllerId, uri, cellHandle) {
          const book = byUri(uri);
          const cell = book?.cells.find(c => c.handle === cellHandle);
          if (!cell) return;
          cell.running = true;
          cell.pending = true;
          failures.clear(cell);
          // As in VS Code, nothing of the last run is left.
          cell.internalMetadata = { ...cell.internalMetadata, ...noRun };
          changeModel(book, [{ kind: Change.ChangeCellInternalMetadata, index: book.cells.indexOf(cell),
            internalMetadata: cell.internalMetadata }], false).catch(report);
          status.update(book, cell);
          book.cellRevision++;
          executionMenusChanged();
          executions.set(handle, { book, cell });
          variables.started(book);
          notify(book, 'output', { handle: cellHandle, ...cellPreview(book, cell, undefined, false), running: true, dirty: false });
        },
        $updateExecution(handle, { value }) {
          const execution = executions.get(handle);
          if (execution) executionUpdate(execution, value);
        },
        $completeExecution(handle, { value }) {
          const execution = executions.get(handle);
          if (!execution) return;
          executions.delete(handle);
          execution.cell.running = false;
          execution.book.cellRevision++;
          executionUpdate(execution, [value]);
          failures.ended(execution.book, execution.cell);
          variables.ended(execution.book);
          dispatch(values.ended(execution.book, execution.cell));
        },
      },
    },
  };
}
