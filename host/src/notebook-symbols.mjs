// The symbols in code cells, for the outline of a notebook.
import { CellKind } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';

/** VS Code looks at no more cells than these. */
const most = 50;
const pause = 300;

export function createNotebookSymbols({ symbols, about, notify }) {
  const asked = new Set();
  let timer;

  /** Without `handles`, these are the first cells with code. The answer leaves
   * out cells that changed meanwhile. */
  async function ask(book, { handles } = {}) {
    asked.add(book);
    const wanted = cell => cell.cellKind === CellKind.Code && (!handles || handles.includes(cell.handle));
    const cells = await Promise.all(book.cells.filter(wanted).slice(0, most).map(async cell => {
      const doc = about(book, cell);
      const items = await symbols.inCell(doc).catch(() => []);
      return about(book, cell).text === doc.text && { handle: cell.handle, items };
    }));
    if (!book.closed) notify(book, 'symbols', { cells: cells.filter(Boolean) });
  }

  // An extension for the language can start later than the notebook opens.
  symbols.onChange(() => {
    clearTimeout(timer);
    timer = setTimeout(() => { for (const book of asked) void ask(book); }, pause);
  });

  return { ask, forget: book => { asked.delete(book); } };
}
