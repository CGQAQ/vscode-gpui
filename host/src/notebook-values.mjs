// The values of variables at the ends of lines, after a cell has run. They stay
// until its text changes.
import known from './comment-syntax.json' with { type: 'json' };
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { Range } from 'vs/editor/common/core/range.js';
import { cellKey } from './cell-texts.mjs';
import { lastUses } from './last-uses.mjs';

/** One text for the end of each line. */
export function joined(segments, lengthOf) {
  const lines = Map.groupBy(segments.sort((a, b) => a.line - b.line || a.column - b.column), ({ line }) => line);
  return [...lines].map(([lineNumber, list]) => ({
    position: { lineNumber, column: lengthOf(lineNumber) + 1 },
    label: [...new Set(list.map(({ text }) => text))].join(', '), paddingLeft: true,
  }));
}

export function createCellValues({ docs, mode, provided, show, kernels, comments, isDebugging, report }) {
  const running = new Map();

  function stop(key) {
    running.get(key)?.dispose(true);
    running.delete(key);
  }
  function clear(book, cells = book.cells) {
    for (const cell of cells) {
      const key = cellKey(book, cell);
      stop(key);
      show(key);
    }
  }

  async function read(book, doc, token) {
    const variables = () => kernels.fetch(book, undefined, 'named', 0, token);
    const lines = doc.text.split(/\r?\n/), last = lines.length, column = lines.at(-1).length + 1;
    const items = await provided(doc, new Range(1, 1, last, column),
      { frameId: 0, stoppedLocation: new Range(last, column, last, column) }, token);
    if (!items && mode() !== 'on') return;
    if (!items) return lastUses(doc.text, await variables(), comments(doc.languageId) ?? known[doc.languageId], doc.languageId === 'python');
    const named = items.some(({ type }) => type === 'variable') ? await variables() : [];
    return items.flatMap(({ type, text, variableName: name, range }) => {
      const value = named.find(variable => variable.name === name)?.value;
      if (type === 'variable') text = name && value && `${name} = ${value}`;
      // Expressions need a debugger.
      if (type === 'expression' || !text || !(range?.startLineNumber <= last)) return [];
      return [{ line: range.startLineNumber, column: range.startColumn, text }];
    });
  }

  return {
    clear,
    async ended(book, cell) {
      const key = cellKey(book, cell), doc = docs.get(key);
      if (!doc || !['on', 'auto'].includes(mode())) return;
      if (isDebugging()) return clear(book);
      stop(key);
      const source = new CancellationTokenSource();
      running.set(key, source);
      try {
        const segments = await read(book, doc, source.token);
        if (source.token.isCancellationRequested || !segments || docs.get(key)?.version !== doc.version) return;
        const lines = doc.text.split(/\r?\n/);
        show(key, doc.version, joined(segments, line => lines[line - 1].length));
      } catch (error) {
        if (!source.token.isCancellationRequested) report(error);
      } finally {
        if (running.get(key) === source) stop(key);
      }
    },
  };
}
