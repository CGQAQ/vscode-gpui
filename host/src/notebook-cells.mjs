// Changes to the list of cells that the editor made itself: moving, pasting,
// splitting, joining and taking any of it back. The editor only knows text, so
// metadata and outputs follow a cell here, also while it is out of the notebook.
import { randomUUID } from 'node:crypto';
import { moves, splices } from './cell-order.mjs';
import { touch } from './notebook-metadata.mjs';
import { CellKind, NotebookCellsChangeType as Change } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';

/** What a cell remembers of its last run, before there is one. */
export const noRun = { runStartTime: null, runStartTimeAdjustment: null, runEndTime: null, executionOrder: null, lastRunSuccess: null };

const plain = source => source.replace(/\r\n|\r/g, '\n');

// VS Code gives the outputs of a copy new ids and leaves metadata behind.
const duplicate = ({ outputs }) => ({ metadata: {},
  outputs: outputs.map(output => ({ ...output, outputId: randomUUID(), items: [...output.items] })) });

export function cellChanges({ batch, cancel, changeModel, toModel, renderers, showOutputs, menusChanged }) {
  let copied = [];

  // The same handle brings a cell back. Another one takes its place with all
  // it had, or is a copy of it.
  function make(book, { handle, from, replaces, copy, markup, language, text, version }) {
    const source = copy != null ? copied[copy] : from != null && (book.cells.find(c => c.handle === from) ?? book.retired.get(from));
    const cellKind = markup ? CellKind.Markup : CellKind.Code;
    if (source && from === handle) {
      if (plain(source.source) !== text) source.source = text;
      return Object.assign(source, { cellKind, language, version: version ?? source.version });
    }
    if (handle < book.nextHandle) throw new Error('Duplicate notebook cell');
    const eol = source && source.source.includes('\r\n') ? '\r\n' : '\n';
    return { handle, cellKind, language, source: text.replaceAll('\n', eol), version: version ?? 1,
      ...(!source ? { metadata: {}, outputs: [] }
        : replaces ? { metadata: source.metadata, outputs: source.outputs } : duplicate(source)) };
  }

  return {
    copy(book, event) {
      copied = batch(book, event).map(({ cell }) => ({ source: cell.source, ...duplicate(cell) }));
    },
    async arrange(book, { order, cells }) {
      const added = new Map(cells.map(cell => [cell.handle, make(book, cell)]));
      const before = book.cells;
      const live = new Map(before.map(cell => [cell.handle, cell]));
      const after = order.map(handle => added.get(handle) ?? live.get(handle));
      if (after.includes(undefined) || new Set(after).size !== after.length) throw new Error('Unknown notebook cell');
      const same = after.length === before.length && after.every(cell => live.get(cell.handle) === cell);
      const events = same ? moves(before, after).map(move => ({ kind: Change.Move, ...move }))
        : [{ kind: Change.ModelChange, changes: splices(before, after)
          .map(([index, count, added]) => [index, count, added.map(cell => toModel(book, cell))]) }];
      const stays = new Set(after);
      const removed = before.filter(cell => !stays.has(cell));
      cancel(book, removed);
      for (const cell of removed) {
        renderers.clear(book, cell.handle);
        book.retired.set(cell.handle, cell);
      }
      for (const handle of added.keys()) {
        book.retired.delete(handle);
        book.nextHandle = Math.max(book.nextHandle, handle + 1);
      }
      book.cells = after;
      touch(book, [...added.keys()]);
      book.cellRevision++;
      book.revision++;
      await changeModel(book, events);
      showOutputs(book, [...added.values()].filter(cell => cell.outputs.length), false);
    },
    async clearOutputs(book, event) {
      const targets = batch(book, event).filter(({ cell }) => cell.cellKind === CellKind.Code);
      const events = [];
      for (const { cell, index } of targets) {
        cell.outputs = [];
        events.push({ kind: Change.Output, index, outputs: [] });
        if (cell.running) continue;
        cell.internalMetadata = { ...cell.internalMetadata, ...noRun };
        events.push({ kind: Change.ChangeCellInternalMetadata, index, internalMetadata: cell.internalMetadata });
      }
      if (!events.length) return;
      book.cellRevision++;
      const dirty = !book.serializer.options.transientOutputs;
      await changeModel(book, events, dirty, true);
      showOutputs(book, targets.map(({ cell }) => cell), dirty);
      menusChanged();
    },
    /** The file has other outputs for these cells. */
    async changeOutputs(book, changes) {
      const events = [];
      for (const [cell, { outputs, internalMetadata }] of changes) {
        const index = book.cells.indexOf(cell);
        cell.outputs = outputs;
        cell.internalMetadata = { ...cell.internalMetadata, ...noRun, ...internalMetadata };
        events.push({ kind: Change.Output, index, outputs },
          { kind: Change.ChangeCellInternalMetadata, index, internalMetadata: cell.internalMetadata });
      }
      book.cellRevision++;
      await changeModel(book, events, false);
      showOutputs(book, changes.map(([cell]) => cell), false);
      menusChanged();
    },
    async language(book, { handle, language }) {
      const index = book.cells.findIndex(cell => cell.handle === handle);
      if (index === -1) throw new Error('Unknown notebook cell');
      book.cells[index].language = language;
      touch(book, [handle]);
      book.cellRevision++;
      book.revision++;
      await changeModel(book, [{ kind: Change.ChangeCellLanguage, index, language }]);
    },
    /** How the editor shows a cell, for the conditions of commands. */
    look(book, { view, handle, editing, input, output, lines }) {
      const cell = book.cells.find(cell => cell.handle === handle);
      if (!cell) return;
      (book.editors.get(view) ?? book.front).looks.set(handle, { editing, input, output, lines });
      book.cellRevision++;
      menusChanged();
    },
  };
}
