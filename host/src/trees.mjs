import { basename } from 'node:path';
import { extendSelection, restoreSelection, selectAll, selectRow, topOf, unhidden } from './tree-selection.mjs';
import { treeMenus } from './tree-menus.mjs';
import { treeDragOptions, treeDrags } from './tree-drag.mjs';
import { treeItems } from './tree-items.mjs';
import { picture, shortName } from './item-icons.mjs';
import { plainTip } from './rich-tips.mjs';
import { messageParts } from './tree-message.mjs';
import { keyOf } from './texts.mjs';
import { withClick } from './click-options.mjs';
import { extUri } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';

const keys = new Set(['fold', 'selectAll', 'clear', 'collapseAll', 'collapseDeep']);

/** A path as somebody would write it. */
const placeOf = uri => uri.scheme === 'file' ? uri.fsPath : uri.toString(true);

const iconOf = ({ themeIcon, icon, iconDark, resourceUri, collapsibleState }) => picture({
  theme: themeIcon, images: icon && [icon, iconDark ?? icon], resource: resourceUri, folder: !!collapsibleState });

// Children that come at once don't need a line that moves.
const soon = 150;

// Items and converted command arguments live in the extension host. GPUI
// receives only the current visible rows and returns opaque item handles.
export function createTrees({ ext, views, send, execute, dispatch, menus, activate, log, places, progress }) {
  // The host has trees of its own. They need no answers of an extension.
  const own = new Map();
  const api = new Proxy(ext.ExtHostTreeViews, { get: (all, name) => (id, ...args) =>
    !own.has(id) ? all[name](id, ...args) : name === '$getChildren' ? [[0, ...own.get(id)]] : undefined });
  const trees = new Map();
  const drags = treeDrags(api, trees, dispatch, places);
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
  // Alt also opens or closes the rows inside. What was never open stays
  // closed.
  async function turnAll(tree, item, open) {
    const turned = tree.all.seen(item).filter(({ handle, collapsibleState }) =>
      (tree.expanded.get(handle) ?? collapsibleState === 2) !== open);
    for (const { handle } of turned) tree.expanded.set(handle, open);
    for (const { handle } of turned) await api.$setExpanded(tree.id, handle, open);
    return rebuild(tree);
  }
  // Keys that only change what is focused, selected or open.
  async function press(tree, { action, handle, extend, open, hidden }) {
    const { rows } = tree;
    if (action === 'focus') {
      if (!tree.items.has(handle)) return;
      if (!extend || !tree.canSelectMany) {
        Object.assign(tree, { focused: handle, anchor: handle });
        return api.$setSelectionAndFocus(tree.id, tree.selection, handle);
      }
      await select(tree, extendSelection(tree, handle));
    } else if (action === 'selectAll') {
      if (tree.canSelectMany) await select(tree, { selection: selectAll(unhidden(tree, hidden)) });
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
  /** A line moves in the view while an extension looks for more. */
  function busy(id) {
    let stop;
    const timer = setTimeout(() => { stop = progress(id); }, soon);
    return () => { clearTimeout(timer); stop?.(); };
  }
  const tell = text => send({ type: 'message', level: 'error', text });
  const boxes = (id, items) => api.$changeCheckboxState(id, items.map(({ handle, checkbox }) => (
    { treeItemHandle: handle, newState: checkbox.isChecked })));

  function tipOf(tree, { tooltip, resourceUri }) {
    if (tooltip != null || tree.resolves) return plainTip(tooltip, tree.resolves);
    // Without one, the window shows the label.
    return resourceUri ? { tooltip: placeOf(URI.revive(resourceUri)) } : {};
  }
  function descriptionOf({ description, resourceUri }) {
    if (typeof description === 'string') return description || undefined;
    if (description === true && resourceUri) return shortName(extUri.dirname(URI.revive(resourceUri)), places.folders()) || undefined;
  }
  /** Some extensions find out about a tooltip or a command only when it is needed. */
  async function resolve(tree, item) {
    if (!tree.resolves) return;
    item.resolving ??= api.$resolve(tree.id, item.handle, CancellationToken.None).then(more => {
      item.tooltip ??= more?.tooltip;
      item.command ??= more?.command;
    });
    await item.resolving;
  }
  async function rebuild(tree, show, reveal, options) {
    drags.invalidate(tree);
    tree.late = false;
    const revision = ++tree.revision;
    tree.resolves ??= await api.$hasResolve(tree.id);
    const opened = [];
    const levels = options?.expand === true ? 1 : Math.min(options?.expand || 0, 3);
    const rows = [];
    const items = new Map();
    const menu = treeMenus(tree, menus, send, () => visible.has(tree.id));
    async function walk(parent, depth, open) {
      if (depth > 64) return;
      const found = await tree.all.inside(parent);
      if (revision !== tree.revision || trees.get(tree.id) !== tree) return;
      const isOpen = ({ handle, collapsibleState }) => !!collapsibleState
        && (tree.expanded.get(handle) ?? collapsibleState === 2);
      // The rows below each other don't wait for each other.
      for (const item of found) if (isOpen(item)) void tree.all.inside(item);
      for (const item of found) {
        if (revision !== tree.revision || trees.get(tree.id) !== tree) return;
        const { handle, resourceUri, collapsibleState, checkbox, accessibilityInformation } = item;
        if (items.has(handle)) continue;
        items.set(handle, item);
        const branch = !!collapsibleState;
        const unfold = handle === reveal ? levels : open;
        if (branch && unfold && !isOpen(item)) {
          tree.expanded.set(handle, true);
          opened.push(handle);
        }
        const expanded = isOpen(item);
        rows.push({
          handle, menu: menu.index(item), branch, expanded, depth, resource: resourceUri && keyOf(URI.revive(resourceUri)), checked: checkbox?.isChecked,
          boxTip: checkbox?.tooltip || undefined, boxSpoken: checkbox?.accessibilityInformation?.label,
          label: item.label?.label ?? basename(resourceUri?.path || handle), highlights: item.label?.highlights,
          icon: iconOf(item),
          description: descriptionOf(item), ...tipOf(tree, item),
          spoken: accessibilityInformation?.label,
        });
        if (expanded) await walk(item, depth + 1, Math.max(0, unfold - 1));
      }
    }
    await walk(undefined, 0, 0);
    if (revision !== tree.revision || trees.get(tree.id) !== tree) return;
    drags.invalidate(tree);
    // A tree that is still loading has no rows either.
    const empty = !rows.length || undefined;
    Object.assign(tree, { rows, items, menu, empty, renderedRevision: revision, version: ++generation });
    await select(tree, restoreSelection(tree, reveal, options));
    if (revision === tree.revision) publish(tree, show, reveal);
    for (const handle of opened) await api.$setExpanded(tree.id, handle, true);
  }
  async function focus(...ids) {
    const previous = visible;
    visible = new Set(ids.filter(id => trees.has(id)));
    const changes = [];
    // Publish the new set before callbacks or context-key reevaluations.
    // Swapping the same two trees between the bars is not a hide/reveal.
    for (const id of new Set([...previous, ...visible])) {
      if (previous.has(id) === visible.has(id) || !trees.has(id)) continue;
      const tree = trees.get(id);
      tree.menu?.refresh();
      changes.push(api.$setVisible(id, visible.has(id)));
      if (tree.late && visible.has(id)) dispatch(rebuild(tree));
    }
    await Promise.all(changes);
  }
  async function show(id, info, options) {
    const tree = get(id);
    tree.preserve = info ? !options?.focus : undefined;
    const parents = (info?.parentChain ?? []).map(({ handle }) => handle).filter(key => !tree.expanded.get(key));
    for (const key of parents) tree.expanded.set(key, true);
    const handle = info?.item.handle;
    if (handle && tree.all.isEmpty) tree.all.clear();
    tree.opened = true;
    publish(tree, true);
    // Until GPUI reports its authoritative layout, opening a tree does not
    // imply that a visible tree on the other side has been replaced.
    await focus(...visible, id);
    await rebuild(tree, false, handle, options);
    for (const key of parents) if (tree.items.has(key)) await api.$setExpanded(id, key, true);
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
    if (action === 'refresh') {
      tree.all.clear();
      return rebuild(tree);
    }
    if (action === 'focus') return press(tree, event);
    if (tree.renderedRevision !== tree.revision || (event.version != null && event.version !== tree.version)) return;
    if (keys.has(action)) return press(tree, event);
    const item = tree.items.get(handle);
    const row = tree.rows.find(row => row.handle === handle);
    if (!item || !row) return;
    if (action === 'unfold') {
      // Something is dragged and waits above the row. That selects nothing.
      if (!row.branch || row.expanded) return;
      tree.expanded.set(handle, true);
      await api.$setExpanded(id, handle, true);
      return rebuild(tree);
    }
    if (action === 'check' && item.checkbox) {
      item.checkbox.isChecked = !item.checkbox.isChecked;
      const changed = tree.all.follow([item]);
      for (const row of tree.rows) row.checked = tree.items.get(row.handle).checkbox?.isChecked;
      await boxes(id, changed);
      return publish(tree);
    }
    const modify = tree.canSelectMany && (event.range || event.toggle);
    await select(tree, selectRow(unhidden(tree, event.hidden), handle, modify ? event : {}));
    if (modify) return publish(tree);
    if (row.branch && (action === 'toggle' || (!item.command && event.expand !== false))) {
      if (event.all) return turnAll(tree, item, !row.expanded);
      tree.expanded.set(handle, !row.expanded);
      await api.$setExpanded(id, handle, !row.expanded);
      return rebuild(tree);
    }
    publish(tree);
    // Rows can wait for a double click.
    if (event.run === false) return;
    if (!item.command) await resolve(tree, item);
    if (item.command) await execute(item.command.id, event.how ? withClick(item.command, event.how) : item.command.arguments);
  }

  function provided(id) {
    if (missed.delete(id)) send({ type: 'viewProvided', viewId: id });
  }
  const all = {
    /** A tree of the host itself, with rows that don't change. */
    add(id, rows) {
      own.set(id, rows);
      all.service.$registerTreeViewDataProvider(id);
    },
    /** The tooltip of a row that has more than a line of text. */
    async tip({ id, handle }) {
      const tree = get(id), item = tree.items.get(handle);
      await resolve(tree, item);
      if (item.tooltip != null) return item.tooltip;
      return item.resourceUri ? placeOf(URI.revive(item.resourceUri)) : tree.rows.find(row => row.handle === handle)?.label;
    },
    show, act, focus, provided, missed: id => missed.add(id), has: id => trees.has(id), shutdown: drags.shutdown,
    refreshMenus() {
      for (const tree of trees.values()) tree.menu?.refresh();
    },
    service: {
      $registerTreeViewDataProvider(id, options = {}) {
        const view = views.get(id + '.focus');
        if (!view) tell('No view is registered with id: ' + id);
        const tree = { id, revision: 0, version: ++generation, ...treeDragOptions(id, options), title: view?.title || id,
          canSelectMany: !!options.canSelectMany, collapseAll: !!options.showCollapseAll, manual: !!options.manuallyManageCheckboxes,
          selection: [], rows: [], expanded: new Map(), items: new Map() };
        tree.all = treeItems(tree, {
          fetch: handles => api.$getChildren(id, handles),
          checked: items => dispatch(boxes(id, items)),
          failed: error => tell(error?.message || String(error)),
          busy: () => busy(id),
        });
        trees.set(id, tree);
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
      $refresh(id, items) {
        const tree = trees.get(id);
        if (!tree) return;
        tree.all.refresh(items);
        if (!tree.opened) return;
        // Nobody sees it, so nothing is asked for until it is there again.
        if (!visible.has(id)) tree.late = true;
        else return rebuild(tree);
      },
      $reveal: show,
      $setMessage(id, message) {
        const tree = get(id);
        tree.message = messageParts(message);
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
  return all;
}
