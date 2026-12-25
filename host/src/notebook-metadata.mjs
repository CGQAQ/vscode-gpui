// Metadata that changes in open notebooks. The workbench has the steps for
// Undo and only knows their numbers. What they change stays on this side.
import { isDeepStrictEqual as equal } from 'node:util';
import { NotebookCellsChangeType as Change } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';

// Extensions gather changes for a moment before they answer.
const patience = 1000;

/** These cells came or got another language just now. As in VS Code, what an
 * extension then notes in them belongs to that change. */
export function touch(book, handles = []) {
  const now = Date.now();
  const last = [...book.fresh ?? []].filter(([, at]) => now - at < patience);
  book.fresh = new Map([...last, ...handles.map(handle => [handle, now])]);
}

// The outputs of a cell stay when somebody goes back, and so does the number
// of its last run, which Jupyter notebooks keep beside them.
const unnumbered = ({ execution_count, ...metadata } = {}) => metadata;

/** What an edit gives a notebook and its cells, as pairs of old and new. Only
 * what the file keeps counts. It is a step of its own unless it belongs to
 * the last change. */
export function changeOf(book, { document, cells = [] }, clean) {
  const { transientDocumentMetadata, transientCellMetadata } = book.serializer.options;
  const same = ([before, after], transient) => equal(clean(before, transient), clean(after, transient));
  const whole = document && [book.metadata, document];
  const all = cells.map(([cell, after]) => [cell, cell.metadata, after]).filter(([, ...pair]) => !same(pair, transientCellMetadata));
  const change = { document: whole && !same(whole, transientDocumentMetadata) ? whole : undefined,
    cells: all.filter(([, ...pair]) => !same(pair.map(unnumbered), transientCellMetadata)) };
  return { change, dirty: !!change.document || all.length > 0,
    own: !!change.document || change.cells.some(([cell]) => !book.fresh?.has(cell.handle)) };
}

export function createMetadata({ changeModel, notify, status, clean }) {
  function put(book, { document, cells = [] }, side) {
    const events = [];
    if (document) {
      book.metadata = document[side];
      events.push({ kind: Change.ChangeDocumentMetadata, metadata: book.metadata });
    }
    for (const [cell, ...pair] of cells) {
      cell.metadata = pair[side];
      const index = book.cells.indexOf(cell);
      if (index !== -1) events.push({ kind: Change.ChangeCellMetadata, index, metadata: cell.metadata });
      status.update(book, cell);
    }
    return events.length ? changeModel(book, events, true, false, document?.[side]) : undefined;
  }
  const now = book => ({ document: clean(book.metadata, book.serializer.options.transientDocumentMetadata),
    cells: new Map(book.cells.map(cell => [cell.handle, clean(cell.metadata, book.serializer.options.transientCellMetadata)])) });

  return {
    /** Another step. The answer is its number. */
    step: (book, change) => (book.metadataSteps ??= []).push(change) - 1,
    replay: (book, { step, undo }) => put(book, book.metadataSteps[step], undo ? 0 : 1),
    /** Give a notebook other metadata. */
    async change(book, metadata) {
      const change = { document: [book.metadata, metadata] };
      notify(book, 'metadata', { step: this.step(book, change) });
      await put(book, change, 1);
    },
    /** The file has what the notebook has now. */
    keep(book) {
      book.savedMetadata = now(book);
      book.fresh = undefined;
    },
    isKept: book => !!book.savedMetadata && equal(book.savedMetadata, now(book)),
  };
}
