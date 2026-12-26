import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { MarshalledId } from 'vs/base/common/marshallingIds.js';
import { CellStatusbarAlignment } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { statusParts } from './item-icons.mjs';

// Commands (including opaque ExtHostCommands delegates) and their cache IDs
// stay in this process. GPUI receives presentation data and revisioned slots.
export function createNotebookStatus({ api, books, shown, notify, execute, dispatch, report }) {
  const providers = new Map();
  const editors = new Map();
  let revision = 0;
  const matches = (provider, book) => provider.viewType === '*' || provider.viewType === book.viewType;
  const release = (result, handle) => {
    // The call has no place for the provider. The hosts need it to find the right one.
    if (result) dispatch(Promise.resolve(api.$releaseNotebookCellStatusBarItems(result.cacheId, handle)));
  };

  function publish(row) {
    const entries = [];
    for (const query of row.queries.values()) {
      for (const item of query.result?.items ?? []) {
        if (typeof item?.text === 'string' && item.text) entries.push({ item, query });
      }
    }
    if (!entries.length && !row.revision) return;
    entries.sort((a, b) => (b.item.priority ?? 0) - (a.item.priority ?? 0));
    const left = [], right = [];
    row.actions = [];
    for (const { item, query } of entries) {
      const tooltip = item.tooltip?.value ?? item.tooltip ?? item.accessibilityInformation?.label;
      const parts = statusParts(item.text.replace(/[\r\n]/g, ' '), item.accessibilityInformation?.label);
      const action = item.command?.id ? row.actions.push({ command: item.command, query }) - 1 : undefined;
      const target = item.alignment === CellStatusbarAlignment.Left ? left : right;
      target.push({ parts, action, tooltip: typeof tooltip === 'string' ? tooltip : undefined });
    }
    // Higher priorities sit toward the outside edge on both sides.
    row.revision = ++revision;
    notify(row.book, 'status', { handle: row.cell.handle, index: row.index, revision, left, right: right.reverse() });
  }

  function cancel(query) {
    clearTimeout(query.timer);
    query.source?.dispose(true);
    query.source = undefined;
  }

  function drop(row, handle) {
    const query = row.queries.get(handle);
    if (!query) return;
    row.queries.delete(handle);
    cancel(query);
    release(query.result, handle);
  }

  function refresh(row, handle) {
    const query = row.queries.get(handle) ?? {};
    row.queries.set(handle, query);
    cancel(query);
    const source = query.source = new CancellationTokenSource();
    // Give the extension host the model change before querying its API cell.
    query.timer = setTimeout(async () => {
      let result;
      try {
        result = await api.$provideNotebookCellStatusBarItems(handle, row.book.uri, row.index, source.token);
      } catch (error) {
        if (query.source === source) report(error);
      }
      if (query.source !== source) {
        release(result, handle);
        return;
      }
      source.dispose();
      query.source = undefined;
      release(query.result, handle);
      query.result = result;
      publish(row);
    }, 0);
  }

  function sync(book, invalidate = false) {
    const rows = editors.get(book) ?? new Map();
    const matching = [...providers].filter(([, provider]) => matches(provider, book));
    const ranges = book.closed || !matching.length ? [] : shown(book).flatMap(({ viewport }) => viewport ?? []);
    for (const [cell, row] of rows) {
      const isShown = ranges.some(({ start, end }) => row.index >= start && row.index < end);
      if (isShown && book.cells[row.index] === cell) continue;
      rows.delete(cell);
      for (const handle of row.queries.keys()) drop(row, handle);
      if (!book.closed) publish(row);
    }
    const seen = new Set();
    for (const { start, end } of ranges) {
      for (let index = start; index < Math.min(end, book.cells.length); index++) {
        // Two editors can show the same cell.
        if (seen.has(index)) continue;
        seen.add(index);
        const cell = book.cells[index];
        const row = rows.get(cell) ?? { book, cell, index, queries: new Map(), actions: [] };
        rows.set(cell, row);
        for (const [handle] of matching) {
          if (invalidate || !row.queries.has(handle)) refresh(row, handle);
        }
      }
    }
    if (rows.size) editors.set(book, rows);
    else editors.delete(book);
  }

  function click(book, { index, handle, revision, action }) {
    if (!Number.isSafeInteger(index) || !Number.isSafeInteger(action)) return;
    const row = editors.get(book)?.get(book.cells[index]);
    const entry = row?.actions[action];
    if (!entry || row.cell.handle !== handle || row.index !== index) return;
    const { command, query } = entry;
    const current = () => !query.source && row.revision === revision && shown(book).length
      && book.cells[index] === row.cell && editors.get(book)?.get(row.cell) === row;
    if (!current()) return;
    const args = command.arguments?.length ? command.arguments : [{
      $mid: MarshalledId.NotebookCellActionContext, ui: true, cell: { handle },
      notebookEditor: { notebookUri: book.uri },
    }];
    dispatch(execute(command.id, args, current));
  }

  return {
    click, sync,
    visibility() { for (const book of books.values()) sync(book); },
    update(book, cell) {
      const row = editors.get(book)?.get(cell);
      if (row) for (const handle of row.queries.keys()) refresh(row, handle);
    },
    shutdown() {
      providers.clear();
      for (const rows of editors.values()) for (const row of rows.values()) {
        for (const handle of row.queries.keys()) drop(row, handle);
      }
      editors.clear();
    },
    service: {
      $registerNotebookCellStatusBarItemProvider(handle, event, viewType) {
        const provider = { event, viewType };
        providers.set(handle, provider);
        for (const book of books.values()) if (matches(provider, book)) sync(book);
      },
      $emitCellStatusBarEvent(event) {
        for (const [handle, provider] of providers) {
          if (event == null || event !== provider.event) continue;
          for (const rows of editors.values()) for (const row of rows.values()) {
            if (row.queries.has(handle)) refresh(row, handle);
          }
        }
      },
      $unregisterNotebookCellStatusBarItemProvider(handle) {
        if (!providers.delete(handle)) return;
        for (const [book, rows] of editors) {
          for (const [cell, row] of rows) {
            if (!row.queries.has(handle)) continue;
            drop(row, handle);
            publish(row);
            if (!row.queries.size) rows.delete(cell);
          }
          if (!rows.size) editors.delete(book);
        }
      },
    },
  };
}
