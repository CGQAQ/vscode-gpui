import { basename } from 'node:path';
import { extendSelection, restoreSelection, selectAll, selectRow, topOf } from './tree-selection.mjs';
import { treeMenus } from './tree-menus.mjs';
import { treeDragOptions, treeDrags } from './tree-drag.mjs';
import { codicon } from './extensions.mjs';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';

const keys = new Set(['fold', 'selectAll', 'clear', 'collapseAll', 'collapseDeep']);

const place = value => {
  const uri = URI.revive(value);
  return uri.scheme === 'file' ? uri.fsPath : uri.path;
};

/** An icon with a name, that of a file in the icon theme, or a picture of the extension. */
function picture({ themeIcon, icon, iconDark, resourceUri, collapsibleState }) {
  if (icon) {
    const images = [icon, iconDark ?? icon].map(value => URI.revive(value));
    return images.every(uri => uri.scheme === 'file') ? { picture: images.map(uri => uri.fsPath) } : undefined;
  }
  const kind = themeIcon?.id;
  if (resourceUri && (!kind || kind === 'file' || kind === 'folder')) {
    return { [(kind ? kind === 'folder' : collapsibleState) ? 'folder' : 'file']: place(resourceUri) };
  }
  const glyph = kind && codicon('$(' + kind + ')');
  return glyph ? { glyph: { id: glyph.iconId, icon: glyph.icon, color: themeIcon.color?.id } } : undefined;
}

// Items and converted command arguments live in the extension host. GPUI
// receives only the current visible rows and returns opaque item handles.
export function createTrees({ ext, views, send, execute, dispatch, menus, activate, log, folders }) {
  const api = ext.ExtHostTreeViews;
  const trees = new Map();
  const drags = treeDrags(api, trees, dispatch, folders);
  let visible = new Set(), generation = 0;
  // Views on the screen that had no provider when Code asked for them.
  const missed = new Set();

  function get(id) {
    const tree = trees.get(id);
    if (!tree) throw new Error('No tree provider registered for ' + id);
    return tree;
  }
  function publish(tree, show = false, reveal) {
    const { id, title, description, message, badge, rows, selection, focused } = tree;
    if (tree.opened && trees.get(id) === tree) {
      send({ type: 'tree', show, preserve: tree.preserve, reveal, tree: { id, title, description: description || undefined, badge,
        message, empty: tree.empty, rows, selection, selected: selection.includes(focused) ? focused : selection[0],
        focused, serial: tree.serial, many: tree.canSelectMany, collapseAll: tree.collapseAll,
        token: tree.menu?.token, actions: tree.menu?.actions,
        version: tree.version, dragTypes: tree.dragTypes, dropTypes: tree.dropTypes } });
    }
  }
  async function select(tree, state) {
    Object.assign(tree, state);
    tree.menu.select();
    await api.$setSelectionAndFocus(tree.id, tree.selection, tree.focused);
  }
  // Close these rows and what was open inside them.
  async function close(tree, rows) {
    for (const { handle } of rows) tree.expanded.set(handle, false);
    for (const { handle } of rows) await api.$setExpanded(tree.id, handle, false);
    return rebuild(tree);
  }
  // Keys that only change what is focused, selected or open.
  async function press(tree, { action, handle, extend, open }) {
    const { rows } = tree;
    if (action === 'focus') {
      if (!tree.items.has(handle)) return;
      if (!extend || !tree.canSelectMany) {
        Object.assign(tree, { focused: handle, anchor: handle });
        return api.$setSelectionAndFocus(tree.id, tree.selection, handle);
      }
      await select(tree, extendSelection(tree, handle));
    } else if (action === 'selectAll') {
      if (tree.canSelectMany) await select(tree, { selection: selectAll(tree) });
    } else if (action === 'clear') {
      await select(tree, { selection: [], anchor: undefined });
    } else if (action === 'collapseAll') {
      // Rows inside closed ones do not open again on their own.
      for (const [key, was] of tree.expanded) if (was) tree.expanded.set(key, false);
      Object.assign(tree, { focused: topOf(rows, tree.focused) });
      return close(tree, rows.filter(row => row.expanded));
    } else {
      const index = rows.findIndex(row => row.handle === handle), row = rows[index];
      if (!row?.branch) return;
      if (action === 'collapseDeep') {
        let end = index + 1;
        while (end < rows.length && rows[end].depth > row.depth) end++;
        await select(tree, selectRow(tree, handle, {}));
        return close(tree, rows.slice(index, end).filter(row => row.expanded));
      }
      if (row.expanded === open) return;
      tree.expanded.set(handle, open);
      await api.$setExpanded(tree.id, handle, open);
      return rebuild(tree);
    }
    publish(tree);
  }
  async function rebuild(tree, show, reveal, options) {
    drags.invalidate(tree);
    const revision = ++tree.revision;
    const rows = [];
    const items = new Map();
    const menu = treeMenus(tree, menus, send, () => visible.has(tree.id));
    async function walk(parent, depth) {
      if (depth > 64) return;
      const result = await api.$getChildren(tree.id, parent ? [parent] : undefined);
      for (const item of result?.[0]?.slice(1) ?? []) {
        if (revision !== tree.revision || trees.get(tree.id) !== tree) return;
        const { handle, resourceUri, collapsibleState, description, tooltip, checkbox, accessibilityInformation } = item;
        if (items.has(handle)) continue;
        items.set(handle, item);
        const branch = !!collapsibleState;
        const expanded = branch && (tree.expanded.get(handle) ?? collapsibleState === 2);
        rows.push({
          handle, menu: menu.index(item), branch, expanded, depth, resource: !!resourceUri, checked: checkbox?.isChecked,
          label: item.label?.label ?? basename(resourceUri?.path || handle), highlights: item.label?.highlights,
          icon: picture(item),
          description: typeof description === 'string' ? description : undefined,
          tooltip: typeof tooltip === 'string' ? tooltip : tooltip?.value,
          spoken: accessibilityInformation?.label,
        });
        if (expanded) await walk(handle, depth + 1);
      }
    }
    await walk(undefined, 0);
    if (revision !== tree.revision || trees.get(tree.id) !== tree) return;
    drags.invalidate(tree);
    // A tree that is still loading has no rows either.
    const empty = !rows.length || undefined;
    Object.assign(tree, { rows, items, menu, empty, renderedRevision: revision, version: ++generation });
    await select(tree, restoreSelection(tree, reveal, options));
    if (revision === tree.revision) publish(tree, show, reveal);
  }
  async function focus(...ids) {
    const previous = visible;
    visible = new Set(ids.filter(id => trees.has(id)));
    const changes = [];
    // Publish the new set before callbacks or context-key reevaluations.
    // Swapping the same two trees between the bars is not a hide/reveal.
    for (const id of new Set([...previous, ...visible])) {
      if (previous.has(id) === visible.has(id) || !trees.has(id)) continue;
      trees.get(id).menu?.refresh();
      changes.push(api.$setVisible(id, visible.has(id)));
    }
    await Promise.all(changes);
  }
  async function show(id, info, options) {
    const tree = get(id);
    tree.preserve = info ? !options?.focus : undefined;
    for (const parent of info?.parentChain ?? []) tree.expanded.set(parent.handle, true);
    const handle = info?.item.handle;
    if (handle && options?.expand) tree.expanded.set(handle, true);
    tree.opened = true;
    publish(tree, true);
    // Until GPUI reports its authoritative layout, opening a tree does not
    // imply that a visible tree on the other side has been replaced.
    await focus(...visible, id);
    await rebuild(tree, false, handle, options);
  }
  async function runMenu(event) {
    // Provider refreshes can reuse IDs even for entirely different elements.
    // Recheck the snapshot and context after activating a command contribution.
    function argument() {
      const tree = trees.get(event.id);
      if (tree?.menu && tree.menu.token === event.token && tree.renderedRevision === tree.revision) {
        return tree.menu.argument(event);
      }
    }
    if (!argument()) return;
    await activate('onCommand:' + event.command);
    const args = argument();
    if (args) await ext.ExtHostCommands.$executeContributedCommand(event.command, ...args);
  }
  async function act(event) {
    const { id, handle, action } = event;
    if (action === 'menu') return runMenu(event);
    if (action === 'drag') return drags.start(event);
    if (action === 'drop') return drags.drop(event);
    if (action === 'dropFiles') return drags.dropFiles(event);
    if (action === 'dragEnd') return drags.end(event.operation);
    const tree = get(id);
    // Which key press this answers, also if the rows have changed since.
    if (event.serial) tree.serial = event.serial;
    if (action === 'refresh') return rebuild(tree);
    if (action === 'focus') return press(tree, event);
    if (tree.renderedRevision !== tree.revision || (event.version != null && event.version !== tree.version)) return;
    if (keys.has(action)) return press(tree, event);
    const item = tree.items.get(handle);
    const row = tree.rows.find(row => row.handle === handle);
    if (!item || !row) return;
    if (action === 'check' && item.checkbox) {
      row.checked = !row.checked;
      await api.$changeCheckboxState(id, [{ treeItemHandle: handle, newState: row.checked }]);
      publish(tree);
      return;
    }
    const modify = tree.canSelectMany && (event.range || event.toggle);
    await select(tree, selectRow(tree, handle, modify ? event : {}));
    if (modify) return publish(tree);
    if (row.branch && (action === 'toggle' || (!item.command && event.expand !== false))) {
      tree.expanded.set(handle, !row.expanded);
      await api.$setExpanded(id, handle, !row.expanded);
      return rebuild(tree);
    }
    publish(tree);
    // Rows can wait for a double click.
    if (event.run === false) return;
    if (!item.command && await api.$hasResolve(id)) {
      const resolved = await api.$resolve(id, handle, CancellationToken.None);
      item.command = resolved?.command;
    }
    if (item.command) await execute(item.command.id, item.command.arguments);
  }

  function provided(id) {
    if (missed.delete(id)) send({ type: 'viewProvided', viewId: id });
  }
  return {
    show, act, focus, provided, missed: id => missed.add(id), has: id => trees.has(id), shutdown: drags.shutdown,
    refreshMenus() {
      for (const tree of trees.values()) tree.menu?.refresh();
    },
    service: {
      $registerTreeViewDataProvider(id, options = {}) {
        trees.set(id, { id, revision: 0, version: ++generation, ...treeDragOptions(id, options),
          title: views.get(id + '.focus')?.title || id,
          canSelectMany: !!options.canSelectMany, collapseAll: !!options.showCollapseAll, selection: [],
          rows: [], expanded: new Map(), items: new Map() });
        provided(id);
      },
      $disposeTree(id) {
        if (trees.has(id)) drags.invalidate(trees.get(id), true);
        visible.delete(id);
        if (trees.get(id)?.opened) {
          missed.add(id);
          send({ type: 'disposeTree', id });
        }
        trees.delete(id);
      },
      $refresh(id) {
        const tree = get(id);
        if (tree.opened) return rebuild(tree);
      },
      $reveal: show,
      $setMessage(id, message) {
        const tree = get(id);
        // An empty string clears the banner, including its layout space.
        tree.message = (typeof message === 'string' ? message : message?.value) || undefined;
        publish(tree);
      },
      $setTitle(id, title, description) {
        const tree = get(id);
        Object.assign(tree, { title: title || views.get(id + '.focus')?.title || id, description });
        publish(tree);
      },
      $setBadge(id, badge) {
        const tree = get(id);
        tree.badge = badge?.value > 0 ? { value: badge.value, tooltip: badge.tooltip ?? '' } : undefined;
        publish(tree);
      },
      $resolveDropFileData: drags.resolveDropFileData,
      // Keep a local diagnostic without submitting product telemetry.
      $logResolveTreeNodeFailure(id) { log('Cannot resolve a tree node for extension ' + id); },
    },
  };
}
