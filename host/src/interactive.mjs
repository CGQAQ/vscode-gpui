// Interactive windows: a notebook that only grows, and a box below it for the
// code that runs next. The box is a text of its own, not a cell of the notebook.
import { Schemas } from 'vs/base/common/network.js';
import { URI } from 'vs/base/common/uri.js';
import { CellKind } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { cellKey } from './cell-texts.mjs';
import { change } from './documents.mjs';
import { createBackups, encode } from './interactive-backups.mjs';
import { boxOf, createRepl } from './repl.mjs';
import { documentSettings } from './settings.mjs';

export const INTERACTIVE = 'interactive';
export const isInteractive = uri => uri?.scheme === Schemas.untitled && uri.path.endsWith('.interactive');

// Cells count from zero, so this is the number of none of them.
const HANDLE = 2 ** 52;
const PLAIN = 'plaintext';

export function createInteractive({ ext, books, serializers, register, reopen, show, close, kernels, configuration, send, putCell,
  changeModel, toModel, activate, dispatch, setContext, storage, report }) {
  const backups = createBackups({ storage, report,
    describe: book => encode(book, kernels().idOf(book) ?? book.wanted,
      documentSettings(configuration, {}).getValue('notebook.backup.sizeLimit')) });
  const taken = new Set();
  // The settings of the moment count for as long as the window is open.
  const isScratch = () => documentSettings(configuration, {}).getValue('interactiveWindow.promptToSaveOnClose') !== true;
  const repl = createRepl({ api: ext.ExtHostNotebook, documents: ext.ExtHostNotebookDocuments, changeModel, toModel, reopen, putCell, isScratch, setContext,
    async keep(book) {
      book.kept ??= await freeName('Repl');
      taken.delete(book.kept);
      await backups.write(book);
    } });
  const open = () => [...books.values()].filter(book => book.input && !book.closed);
  const at = uri => open().find(book => book.uri.toString() === uri.toString());

  function inputAt(uri) {
    const key = uri.toString();
    return open().find(book => book.input.uri.toString() === key);
  }

  /** A kernel lists plain text until it knows its language. */
  function language(book) {
    const [name] = kernels().likely(book)?.supportedLanguages ?? [];
    return name && name !== PLAIN ? name : undefined;
  }

  async function setLanguage(book, languageId) {
    const { input } = book;
    if (!input) return repl.setLanguage(book, languageId);
    input.language = languageId;
    if (book.attached) putCell(book, input);
    await ext.ExtHostDocuments.$acceptModelLanguageChanged(input.uri, languageId);
  }

  /** The box follows the kernel. */
  async function followKernel(book) {
    const languageId = language(book), box = boxOf(book);
    if (!languageId || !box || box.language === languageId) return;
    await setLanguage(book, languageId);
    if (book.attached && !book.closed) send({ type: 'mode', path: cellKey(book, box), languageId, version: box.version });
  }

  async function create({ kept, name = kept, data = { cells: [], metadata: {} }, text = '', language = PLAIN }) {
    const [, number] = kept.split('-');
    const uri = URI.from({ scheme: Schemas.untitled, path: `/${kept}.interactive` });
    const input = { handle: HANDLE, cellKind: CellKind.Code, language, source: '', version: 1, outputs: [],
      uri: URI.from({ scheme: Schemas.vscodeInteractiveInput, path: `/InteractiveInput-${number}` }) };
    await ext.ExtHostInteractive.$willAddInteractiveDocument(input.uri, '\n', language, uri);
    const serializer = serializers.get(INTERACTIVE) ?? { options: {} };
    const book = await register({ uri, serializer, viewType: INTERACTIVE, data, input, scratch: isScratch(), name });
    book.kept = kept;
    if (text) await edit(book, { text });
    // The workbench keeps the path, so there has to be a file.
    await backups.write(book);
    // Nobody waits for these. The extension that opens the window can be one of them.
    for (const event of ['onNotebook:' + INTERACTIVE, 'onNotebookSerializer:' + INTERACTIVE]) dispatch(activate(event));
    setContext('interactiveWindowOpen', true);
    return book;
  }

  const ids = book => ({ notebookUri: book.uri, inputUri: book.input.uri, notebookEditorId: book.id });

  /** Two windows can be about to open, and also one of the last time. */
  async function take(name) {
    if (taken.has(name) || [...books.values()].some(book => book.kept === name)) return false;
    taken.add(name);
    if (!await backups.has(name)) return true;
    taken.delete(name);
    return false;
  }

  async function freeName(kind) {
    let number = 1;
    while (!await take(`${kind}-${number}`)) number++;
    return `${kind}-${number}`;
  }

  /** The command `interactive.open`. Columns count from zero, as in VS Code. */
  async function reveal(options, resource, controllerId, title) {
    const column = typeof options === 'number' ? options : options?.viewColumn;
    const preserveFocus = typeof options === 'object' && !!options?.preserveFocus;
    const uri = resource && URI.revive(resource);
    const shown = isInteractive(uri) && at(uri);
    if (shown) {
      await show(shown.uri, INTERACTIVE, { preserveFocus });
      return ids(shown);
    }
    const kept = await freeName('Interactive');
    const book = await create({ kept, name: title || undefined }).finally(() => taken.delete(kept));
    try {
      if (controllerId) await kernels().select(book, { id: controllerId });
      await followKernel(book);
      await show(book.uri, INTERACTIVE, { position: column, preserveFocus });
    } catch (error) {
      if (!book.closed) await close(book);
      throw error;
    }
    return ids(book);
  }

  /** Open a window again from the file about it. */
  async function recall(kept) {
    const shown = [...books.values()].find(book => book.kept === kept);
    if (shown) return shown;
    const { kernel, repl: about, ...rest } = await backups.read(kept);
    const book = await (about ? repl.recall(about, rest.data, kept) : create({ kept, ...rest }));
    book.wanted = kernel;
    chooseKernel(book);
    return book;
  }

  /** The kernel of the last time can come later than its window. */
  function chooseKernel(book) {
    if (book.wanted && !book.kernel) dispatch(kernels().select(book, { id: book.wanted }));
  }

  /** The user or an extension changed the text in the box. */
  async function edit(book, { text, version }) {
    const { input } = book;
    const source = text.replace(/\r\n|\r/g, '\n');
    const changes = [change(input.source, source)];
    input.source = source;
    input.version = version ?? input.version + 1;
    if (book.attached) putCell(book, input);
    backups.changed(book);
    await ext.ExtHostDocuments.$acceptModelChanged(input.uri, { versionId: input.version, changes, eol: '\n' }, false);
  }

  return {
    inputAt, edit, setLanguage, reveal, recall, keptAt: backups.nameOf, shutdown: backups.shutdown, grew: repl.grew,
    async asRepl(book, label) {
      await repl.start(book, label);
      await followKernel(book);
    },
    kernelChanged(book) {
      if (!boxOf(book) || book.closed) return;
      chooseKernel(book);
      dispatch(followKernel(book));
      backups.changed(book);
    },
    changed(book) {
      if (book.kept && !book.closed) backups.changed(book);
    },
    async closed(book) {
      repl.closed(book);
      if (book.kept) await backups.remove(book);
      if (!book.input) return;
      await ext.ExtHostInteractive.$willRemoveInteractiveDocument(book.input.uri, book.uri);
      if (!open().length) setContext('interactiveWindowOpen', false);
    },
    /** What the workbench has to know of the box. */
    describe(book) {
      const { scratch = false, name, kept } = book, box = boxOf(book);
      const { handle, language, source, version } = box;
      return { title: book.repl?.label ?? name, input: { uri: cellKey(book, box), repl: !!book.repl, scratch, backup: kept && backups.at(kept),
        handle, markup: false, language, text: source.replace(/\r\n|\r/g, '\n'), version } };
    },
  };
}
