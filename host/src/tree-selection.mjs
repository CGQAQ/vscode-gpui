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

export function restoreSelection(tree, reveal, options) {
  if (tree.items.has(reveal) && options?.select) return selectRow(tree, reveal, {});
  const selection = tree.selection.filter(handle => tree.items.has(handle));
  const focused = options?.focus && tree.items.has(reveal) ? reveal
    : tree.items.has(tree.focused) ? tree.focused : selection[0];
  return { selection, focused, anchor: tree.items.has(tree.anchor) ? tree.anchor : focused };
}
