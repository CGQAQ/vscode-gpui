// The tree without the rows that a search hides.
export function unhidden(tree, hidden) {
  if (!Array.isArray(hidden) || !hidden.length) return tree;
  const rows = tree.rows.filter(row => !hidden.includes(row.handle));
  const known = handle => rows.some(row => row.handle === handle) ? handle : undefined;
  return { ...tree, rows, focused: known(tree.focused), anchor: known(tree.anchor) };
}

// Keep focus independent of selection. A Cmd/Ctrl click can remove the
// focused row from the selection while leaving it as the next Shift anchor.
export function selectRow(tree, handle, { range, toggle }) {
  if (tree.canSelectMany && range) {
    const { rows } = tree;
    const selected = new Set(tree.selection);
    const anchor = tree.anchor ?? tree.focused ?? handle;
    const start = rows.findIndex(row => row.handle === anchor);
    const end = rows.findIndex(row => row.handle === handle);
    // As in Code - OSS ListWidget.changeSelection, replace the contiguous
    // run at the anchor. Disjoint runs survive extending and shrinking it.
    let left = start, right = start;
    while (left > 0 && selected.has(rows[left - 1].handle)) left--;
    while (right + 1 < rows.length && selected.has(rows[right + 1].handle)) right++;
    const low = Math.min(start, end), high = Math.max(start, end);
    const selection = rows.filter((row, i) => (low <= i && i <= high)
      || ((i < left || i > right) && selected.has(row.handle))).map(row => row.handle);
    return { anchor, focused: handle, selection };
  }
  let selection = [handle];
  if (tree.canSelectMany && toggle) {
    selection = tree.selection.includes(handle)
      ? tree.selection.filter(key => key !== handle)
      : [...tree.selection, handle];
  }
  return { anchor: handle, focused: handle, selection };
}

// Shift and an arrow key select each row that the focus reaches, and give
// it up again on the way back.
export function extendSelection({ focused, selection }, handle) {
  if (handle === focused) return {};
  return { focused: handle, selection: selection.includes(handle)
    ? selection.filter(key => key !== focused) : [...selection, handle] };
}

function parentOf(rows, index) {
  let parent = index - 1;
  while (parent >= 0 && rows[parent].depth >= rows[index].depth) parent--;
  return parent;
}

// The first time everything beside the focused row, the next time also the
// row above them.
export function selectAll({ rows, focused, selection }) {
  const start = focused && !selection.includes(focused) ? focused : selection[0];
  const index = rows.findIndex(row => row.handle === start);
  const scope = index < 0 ? -1 : parentOf(rows, index);
  let end = scope + 1;
  while (end < rows.length && (scope < 0 || rows[end].depth > rows[scope].depth)) end++;
  const next = rows.slice(scope + 1, end).map(row => row.handle);
  if (scope >= 0 && next.length === selection.length) next.unshift(rows[scope].handle);
  return next;
}

// The row that stays on the screen when everything is closed.
export function topOf(rows, handle) {
  let index = rows.findIndex(row => row.handle === handle);
  while (index > 0 && rows[index].depth) index--;
  return rows[index]?.handle;
}

export function restoreSelection(tree, reveal, options) {
  if (tree.items.has(reveal) && options?.select) return selectRow(tree, reveal, {});
  const selection = tree.selection.filter(handle => tree.items.has(handle));
  const focused = options?.focus && tree.items.has(reveal) ? reveal
    : tree.items.has(tree.focused) ? tree.focused : selection[0];
  return { selection, focused, anchor: tree.items.has(tree.anchor) ? tree.anchor : focused };
}
