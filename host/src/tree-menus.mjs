import { randomUUID } from 'node:crypto';

// TreeMenus in Code - OSS overlays view and viewItem on the tree context.
// Keep provider values in the host and reuse a table for identical rows.
export function treeMenus(tree, menus, send, isVisible) {
  const indexes = new Map();
  const contexts = [undefined]; // table zero belongs to the view title
  const token = randomUUID();
  let actions, previous;

  function index(item) {
    const key = item.contextValue;
    if (!indexes.has(key)) indexes.set(key, contexts.push(key) - 1);
    return indexes.get(key);
  }
  function entries(i) {
    return menus.tree(i ? 'view/item/context' : 'view/title', {
      view: tree.id, viewItem: contexts[i],
      listFocus: isVisible(), focusedView: isVisible() ? tree.id : undefined,
    });
  }
  function refresh() {
    const next = contexts.map((_, i) => {
      const primary = [], context = [];
      const group = i ? 'inline' : 'navigation';
      for (const entry of entries(i)) {
        // Entries without a usable icon, submenus and overflow remain
        // accessible in the native menu, never as clipped text buttons.
        if (entry.group === group && entry.icon && primary.length < 3) primary.push(entry);
        else context.push(entry);
      }
      return { primary, context };
    });
    const serialized = JSON.stringify(next);
    if (previous === serialized) return;
    actions = next;
    if (previous !== undefined) send({ type: 'treeMenus', id: tree.id, token, actions });
    previous = serialized;
  }
  function argument({ handle, command }) {
    if (!isVisible() || typeof command !== 'string') return;
    const item = handle == null ? undefined : tree.items.get(handle);
    if (handle != null && !item) return;
    const i = item ? indexes.get(item.contextValue) : 0;
    if (i == null || !menus.enabledCommand(entries(i), command)) return;
    // ExtHostTreeViews' argument processor revives the original provider
    // element (including object identity) from these Code - OSS handles.
    return item ? { $treeViewId: tree.id, $treeItemHandle: handle }
      : { $treeViewId: tree.id, $selectedTreeItems: true, $focusedTreeItem: true };
  }
  return { token, index, refresh, argument, get actions() { return actions; } };
}
