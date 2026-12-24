// REPLs: a notebook whose last cell is the box for the code that runs next.
// The cells above it are what ran. Extensions ask for one with `asRepl`.
import { Schemas } from 'vs/base/common/network.js';
import { URI } from 'vs/base/common/uri.js';
import { CellKind, NotebookCellsChangeType as Change } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { SerializableObjectWithBuffers as Envelope } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';

export const REPL = 'repl';

/** The box below the cells, if the notebook has one. */
export const boxOf = book => book.input ?? (book.repl ? book.cells.at(-1) : undefined);
/** The cells that the editor shows as cells. */
export const cellsAbove = book => book.repl ? book.cells.slice(0, -1) : book.cells;

/** Nothing is lost when this notebook closes. */
export function makeScratch(book) {
  book.scratch = true;
  Object.defineProperty(book, 'dirty', { get: () => false, set() {} });
}

function labelOf({ scheme, path }) {
  const [, number] = scheme === Schemas.untitled && /Untitled-(\d+)/.exec(path) || [];
  const name = number ?? path.split('/').pop();
  return name ? 'REPL - ' + name : 'REPL';
}

export function createRepl({ api, documents, changeModel, toModel, reopen, keep, putCell, isScratch, setContext }) {
  let recent;

  async function change(book, label) {
    const last = book.cells.at(-1);
    if (!last || last.cellKind === CellKind.Markup || last.outputs.length || last.internalMetadata?.executionOrder != null) {
      const cell = { handle: book.nextHandle++, cellKind: CellKind.Code, language: 'python', source: '', version: 1, outputs: [], metadata: {} };
      const index = book.cells.push(cell) - 1;
      await changeModel(book, [{ kind: Change.ModelChange, changes: [[index, 0, [toModel(book, cell)]]] }]);
    }
    book.repl = { label: label || labelOf(book.uri) };
    book.cellRevision++;
    if (!book.path && isScratch()) {
      const { dirty } = book;
      makeScratch(book);
      if (dirty) await documents.$acceptDirtyStateChanged(book.uri, false);
    }
    // Extensions know by the kind of an editor whether it is a REPL.
    const { id, uri, selections, cells } = book;
    await api.$acceptDocumentAndEditorsDelta(new Envelope({ removedEditors: [id] }));
    await api.$acceptDocumentAndEditorsDelta(new Envelope({ addedEditors: [{ id, documentUri: uri, viewType: REPL,
      selections, visibleRanges: [{ start: 0, end: cells.length }] }] }));
    if (!book.path) await keep(book);
  }

  return {
    /** Show a notebook as a REPL from now on. */
    start: (book, label) => book.starting ??= change(book, label),
    /** A REPL of the last time, with the name of its file. */
    async recall({ uri, viewType, label, dirty }, data, kept) {
      const book = await reopen({ uri: URI.parse(uri), viewType, content: data, dirty });
      book.kept = kept;
      await this.start(book, label);
      return book;
    },
    async setLanguage(book, language) {
      const index = book.cells.length - 1, cell = book.cells[index];
      cell.language = language;
      book.cellRevision++;
      if (book.attached) putCell(book, cell);
      await changeModel(book, [{ kind: Change.ChangeCellLanguage, index, language }]);
    },
    /** Cells came into the notebook. Commands go to the REPL where that was last. */
    grew(book) {
      if (book.repl && recent !== book) setContext('mostRecentReplEditor', (recent = book).uri.toString());
    },
    closed(book) {
      if (recent !== book) return;
      recent = undefined;
      setContext('mostRecentReplEditor', undefined);
    },
  };
}
