import { randomUUID } from 'node:crypto';

// Retain only context commands available for every selected item. Keep
// submenu structure, and disable a command if any selected row disables it.
function commonActions(groups) {
  function commands(items, result = new Map()) {
    for (const item of items) {
      if (item.children) commands(item.children, result);
      else result.set(item.id, item.enabled);
    }
    return result;
  }
  const common = commands(groups[0]);
  for (const group of groups.slice(1)) {
    const other = commands(group);
    for (const id of common.keys()) {
      if (!other.has(id)) common.delete(id);
      else if (!other.get(id)) common.set(id, 0);
    }
  }
  function filter(items) {
    const result = [];
    for (const item of items) {
      if (item.children) {
        const children = filter(item.children);
        if (children.length) result.push({ ...item, children });
      } else if (common.has(item.id)) result.push({ ...item, enabled: common.get(item.id) });
    }
    return result;
  }
  return filter(groups[0]);
}

// TreeMenus in Code - OSS overlays view and viewItem on the tree context.
// Keep provider values in the host and reuse a table for identical rows.
export function treeMenus(tree, menus, send, isVisible) {
  const indexes = new Map();
  const contexts = [undefined]; // table zero belongs to the view title
  let token = randomUUID(), actions, previous;
  let selected = new Set(), variants = new Map();

  function index(item) {
    const key = item.contextValue;
    if (!indexes.has(key)) indexes.set(key, contexts.push(key) - 1);
    return indexes.get(key);
  }
  function tableIndex(handle) {
    const i = indexes.get(tree.items.get(handle).contextValue);
    return selected.has(handle) ? variants.get(i) ?? i : i;
  }
  function select() {
    if (tree.canSelectMany) {
      // A native menu callback must never silently target a newer selection.
      token = randomUUID();
      selected = new Set(tree.selection);
      variants = new Map();
      for (const handle of selected) {
        const i = indexes.get(tree.items.get(handle).contextValue);
        if (!variants.has(i)) variants.set(i, contexts.length + variants.size);
      }
      if (variants.size < 2) variants.clear();
      for (const row of tree.rows) row.menu = tableIndex(row.handle);
    }
    refresh(true);
  }
  function build() {
    const next = contexts.map((viewItem, i) => {
      const entries = menus.tree(i ? 'view/item/context' : 'view/title', {
        view: tree.id, viewItem, listSupportsMultiselect: tree.canSelectMany,
        listHasSelectionOrFocus: !!(tree.selection.length || tree.focused),
        listMultiSelection: tree.selection.length > 1, listDoubleSelection: tree.selection.length === 2,
        listFocus: isVisible(), focusedView: isVisible() ? tree.id : undefined,
      });
      const primary = [], context = [];
      const group = i ? 'inline' : 'navigation';
      for (const entry of entries) {
        // Entries without a usable icon, submenus and overflow remain
        // accessible in the native menu, never as clipped text buttons.
        if (entry.group === group && entry.icon && primary.length < 3) primary.push(entry);
        else context.push(entry);
      }
      return { primary, context };
    });
    if (variants.size) {
      const context = commonActions([...variants.keys()].map(i => next[i].context));
      // Inline actions stay scoped to their individual row.
      for (const [i, variant] of variants) next[variant] = { primary: next[i].primary, context };
    }
    return next;
  }
  function refresh(full = false) {
    const next = build();
    const serialized = JSON.stringify(next);
    if (previous === serialized) return;
    actions = next;
    if (!full) send({ type: 'treeMenus', id: tree.id, token, actions });
    previous = serialized;
  }
  function argument({ handle, command }) {
    if (!isVisible() || typeof command !== 'string') return;
    if (handle != null && !tree.items.has(handle)) return;
    const { primary, context } = build()[handle == null ? 0 : tableIndex(handle)];
    if (!menus.enabledCommand([...primary, ...context], command)) return;
    // ExtHostTreeViews' argument processor revives the original provider
    // element (including object identity) from these Code - OSS handles.
    const item = key => ({ $treeViewId: tree.id, $treeItemHandle: key });
    const args = [handle == null ? { $treeViewId: tree.id, $selectedTreeItems: true, $focusedTreeItem: true } : item(handle)];
    if (selected.size > 1 && (handle == null || selected.has(handle))) args.push(tree.selection.map(item));
    return args;
  }
  return { get token() { return token; }, index, select, refresh, argument, get actions() { return actions; } };
}
