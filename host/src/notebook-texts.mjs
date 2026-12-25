// Changes to the text of cells that extensions, formatters and a save make.
// The workbench has the editors. It makes each change and then tells the host.
import { CellUri } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { URI } from 'vs/base/common/uri.js';

/** The workbench and positions in edits know only one kind of line break. */
export const plain = source => source.replace(/\r\n|\r/g, '\n');

export const isCellText = ({ resource, cellEdit }) => !cellEdit && resource?.scheme === CellUri.scheme;

export function createTextChanges({ byUri, cellDocument, request, edit, editTransaction }) {
  // Nothing else may change or run these notebooks meanwhile.
  async function hold(books, work) {
    const { promise, resolve } = Promise.withResolvers();
    for (const book of books) book.pendingEdit = promise;
    try { return await work(); } finally {
      for (const book of books) book.pendingEdit = undefined;
      resolve();
    }
  }
  const isFree = book => !book.closed && !book.saving && !book.pendingEdit;

  function plan(edits) {
    const books = new Map();
    for (const { resource, textEdit, versionId, metadata } of edits) {
      const uri = URI.revive(resource), cell = cellDocument(uri);
      if (!cell || !textEdit || metadata?.needsConfirmation || (versionId != null && versionId !== cell.version)) return;
      const book = byUri(CellUri.parse(uri).notebook);
      if (!isFree(book)) return;
      if (!books.has(book)) books.set(book, new Map());
      const cells = books.get(book);
      if (!cells.has(cell)) cells.set(cell, []);
      cells.get(cell).push(textEdit);
    }
    return [...books].map(([book, cells]) => ({ book, cells: [...cells].flatMap(([cell, list]) => {
      const before = plain(cell.source);
      const changes = list.map(edit => ({ ...edit, eol: undefined }));
      const { text, spans } = editTransaction(before, changes, undefined, book.uri.path, false, { minimal: true });
      return text === before ? [] : [{ handle: cell.handle, text, spans }];
    }) })).filter(({ cells }) => cells.length);
  }

  return {
    /** All edits are one step to undo in each notebook. */
    async apply(edits) {
      let plans;
      try { plans = plan(edits); } catch { return false; }
      if (!plans?.length) return !!plans;
      return hold(plans.map(({ book }) => book), async () => {
        const shown = plans.filter(({ book }) => book.attached);
        const wire = shown.map(({ book, cells }) => ({ id: book.id, revision: book.revision, cells }));
        if (shown.length && !(await request({ type: 'cellTexts', edits: wire })).ok) return false;
        for (const { book, cells } of plans) {
          if (!book.attached) for (const cell of cells) await edit(book, cell);
        }
        return true;
      });
    },
    /** Trailing whitespace, or the last lines. The editor knows strings, and where the user is typing. */
    async tidy(book, step, typing = false) {
      if (!book.attached || !isFree(book)) return;
      await hold([book], () => request({ type: 'tidyCells', id: book.id, revision: book.revision, step, typing }));
    },
  };
}
