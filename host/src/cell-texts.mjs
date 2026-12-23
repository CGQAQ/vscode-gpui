// The cells of the notebooks in tabs, as texts that every feature finds by
// their key. Notebooks tell extensions about their cells themselves.
import { CellUri } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { keyOf } from './texts.mjs';

const keys = new WeakMap();

export const isCell = key => !!key?.startsWith(CellUri.scheme + ':');

export function cellKey(book, cell) {
  if (!keys.has(cell)) keys.set(cell, keyOf(CellUri.generate(book.uri, cell.handle)));
  return keys.get(cell);
}

/** What the editor puts around the handle of a cell to name it. */
export function cellAddress(book) {
  const [before, handle, after] = keyOf(CellUri.generate(book.uri, 0)).split(/(?<=#)W(0)(?=s)/);
  if (handle !== '0') throw new Error('Unknown form of a cell address');
  return { before, after };
}

export function createCellTexts({ docs, added, changed }) {
  const shown = new Map();

  function put(book, cell) {
    const path = cellKey(book, cell);
    const last = docs.get(path);
    const crlf = cell.source.includes('\r\n');
    const text = cell.source.replace(/\r\n|\r|\n/g, crlf ? '\r\n' : '\n');
    const { version, language: languageId } = cell;
    if (last?.version === version && last.languageId === languageId && last.text === text) return path;
    const next = { encoding: 'utf8', ...last, path, text, crlf, version, languageId,
      notebook: { uri: book.uri, type: book.viewType } };
    docs.set(path, next);
    if (last) changed(last, next);
    if (last?.languageId !== languageId) added(languageId);
    return path;
  }

  return {
    put,
    /** Returns the keys of cells that have gone. */
    sync(book) {
      const now = new Set(book.closed || !book.attached ? [] : book.cells.map(cell => put(book, cell)));
      const gone = [...shown.get(book) ?? []].filter(key => !now.has(key));
      for (const key of gone) docs.delete(key);
      if (now.size) shown.set(book, now);
      else shown.delete(book);
      return gone;
    },
  };
}
