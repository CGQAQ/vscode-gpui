// Commands that extensions run for cells by their places, or for the box of a
// notebook by its address. The notebook doesn't have to be the one in front.
import { URI } from 'vs/base/common/uri.js';
import { CellKind } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { boxOf } from './repl.mjs';

const RUN = 'notebook.cell.execute', STOP = 'notebook.cell.cancelExecution', ALL = 'notebook.execute';
const BOXES = ['interactive.execute', 'repl.execute'];
const isRange = value => Number.isSafeInteger(value?.start) && Number.isSafeInteger(value?.end);

export function cellCommands({ active, byUri, run, cancel, show, notify, request }) {
  return {
    takesPlace(id, arg) {
      if (BOXES.includes(id)) return !!arg && URI.isUri(URI.revive(arg));
      if (id === ALL) return typeof arg?.scheme === 'string';
      return (id === RUN || id === STOP) && (isRange(arg) || Array.isArray(arg?.ranges));
    },
    async runAt(id, arg, document) {
      if (BOXES.includes(id)) {
        const book = byUri(arg);
        if (!book?.attached || !boxOf(book)) return;
        await show(book.uri);
        return request({ type: 'nativeCommand', id });
      }
      if (id === ALL) {
        const book = byUri(arg);
        const code = book?.attached ? book.cells.filter(cell => cell.cellKind === CellKind.Code && !cell.running) : [];
        if (code.length) await run(book, { handles: code.map(cell => cell.handle) });
        return;
      }
      const { ranges = [arg], document: uri = document, autoReveal } = arg;
      const book = uri && byUri(uri) || active();
      if (!book) return;
      const cells = new Set(ranges.filter(isRange).flatMap(({ start, end }) => book.cells.slice(start, end)));
      if (id === STOP) return cancel(book, [...cells]);
      const code = [...cells].filter(cell => cell.cellKind === CellKind.Code && !cell.running);
      if (!code.length) return;
      if (autoReveal && book.attached) notify(book, 'position', { cell: book.cells.indexOf(code[0]), select: false });
      await run(book, { handles: code.map(cell => cell.handle) });
    },
  };
}
