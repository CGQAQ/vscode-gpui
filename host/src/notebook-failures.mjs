// The place where a cell failed. It is marked in the text and is a problem
// like others, until the cell runs again or changes.

/** The workbench finds the place by this name. */
export const FAILURES = 'workbench.notebook.cellDiagnostics';
const ERROR = 8;

export function createCellFailures({ problems, isWanted, uriOf }) {
  const marked = new Map();

  function clear(cell) {
    const uri = marked.get(cell)?.uri;
    if (marked.delete(cell)) problems.$changeMany(FAILURES, [[uri, []]]);
  }

  return {
    clear,
    has: cell => marked.has(cell),
    /** A run is over. */
    ended(book, cell) {
      clear(cell);
      const { lastRunSuccess, error } = cell.internalMetadata ?? {};
      if (lastRunSuccess || !error?.location || !isWanted()) return;
      const { name, message, location: at } = error;
      const uri = uriOf(book, cell);
      marked.set(cell, { book, uri, silent: !cell.outputs.length });
      problems.$changeMany(FAILURES, [[uri, [{
        severity: ERROR, source: 'Cell Execution Error', message: name ? `${name}: ${message}` : message,
        startLineNumber: at.startLineNumber + 1, startColumn: at.startColumn + 1,
        endLineNumber: at.endLineNumber + 1, endColumn: at.endColumn + 1,
      }]]]);
    },
    /** Something in a notebook changed. Cells can have left it. */
    changed(book) {
      for (const [cell, { book: own, silent }] of marked) {
        if (own !== book) continue;
        if (book.closed || !silent && !cell.outputs.length || !book.cells.includes(cell)) clear(cell);
      }
    },
    settingsChanged() {
      if (!isWanted()) for (const cell of [...marked.keys()]) clear(cell);
    },
  };
}
