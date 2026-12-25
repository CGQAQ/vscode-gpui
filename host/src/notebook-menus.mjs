import { MarshalledId } from 'vs/base/common/marshallingIds.js';

export const cellTitle = 'notebook/cell/title';
/** An interactive window has menus of its own. */
export const interactiveMenus = { toolbar: 'interactive/toolbar', cell: 'interactive/cell/title' };
export const notebookMenus = { toolbar: 'notebook/toolbar', cell: cellTitle };
/** The menu beside the button that runs a cell. */
export const cellRun = 'notebook/cell/execute';

// Only the keys referenced by a when clause or command enablement need
// to distinguish rows. Most notebooks share two or three action tables.
export function cellDependencies(menus, enablement, expression, title = cellTitle) {
  if (!menus.has(title)) return;
  const keys = new Set();
  const visit = (name, parents) => {
    if (parents.includes(name) || parents.length >= 8) return;
    for (const item of menus.get(name) ?? []) {
      if (!item) continue;
      for (const raw of [item.when, enablement.get(item.command), enablement.get(item.alt)]) {
        for (const key of expression(raw)?.keys() ?? []) keys.add(key);
      }
      if (item.submenu) visit(item.submenu, [...parents, name]);
    }
  };
  visit(title, []);
  return [...keys];
}

export function cellTables(book, dependencies, build) {
  if (!dependencies) return;
  const rows = [], tables = [];
  const contexts = new Map(), actions = new Map();
  for (const cell of book.cells) {
    const values = book.cellKeys(cell);
    const key = JSON.stringify(dependencies.map(name => values[name]));
    let table = contexts.get(key);
    if (table === undefined) {
      const entries = build(values);
      // A notebookCellResource expression can match many distinct URIs.
      // Intern identical results before sending them across the pipe.
      const serialized = JSON.stringify(entries);
      table = actions.get(serialized);
      if (table === undefined) {
        table = tables.push(entries) - 1;
        actions.set(serialized, table);
      }
      contexts.set(key, table);
    }
    rows.push([cell.handle, table]);
  }
  return { rows, tables };
}

// The pinned ExtHostNotebook argument processor restores the original
// NotebookCell from this pair, including a non-focused cell.
export function cellArguments(book, { cells: title, runs }, { index, handle, command, run }, enabled) {
  const cells = run ? runs : title;
  if (!cells || !Number.isSafeInteger(index) || !Number.isSafeInteger(handle)) return;
  const row = cells.rows[index];
  if (!row || row[0] !== handle || book.cells[index]?.handle !== handle
      || !enabled(cells.tables[row[1]], command, 1)) return;
  return [{
    $mid: MarshalledId.NotebookCellActionContext, ui: true, source: 'cellToolbar',
    notebookEditor: { notebookUri: book.uri }, cell: { handle },
  }];
}
