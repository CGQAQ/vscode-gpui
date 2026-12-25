import { randomUUID } from 'node:crypto';
import { MarshalledId } from 'vs/base/common/marshallingIds.js';

// One table per distinct TimelineItem context and selection state. A token
// binds a native popup to that exact set of items, actions and arguments.
export function timelineMenus(scope, menus, workspaceProviders) {
  let { pinned, focused } = scope;
  let selection = [], token, previous, last;
  const entries = new Map();

  function active(entry) {
    return entry && !entry.state.refreshing && scope.sources.get(entry.source) === entry.state
      && entry.state.entries.get(entry.handle) === entry;
  }

  function context() {
    const multi = selection.length > 1;
    const double = selection.length === 2;
    const comparable = double && selection.every(key => key === null || entries.get(key)?.resource);
    const selected = new Set(selection);
    const base = {
      view: 'timeline', timelineFocused: focused, focusedView: focused ? 'timeline' : undefined,
      timelineHasProvider: !!scope.sources.size || !!workspaceProviders.size,
      timelineHasWorkspaceProvider: !!workspaceProviders.size,
      timelineForWorkspace: !scope.uri, timelineFollowActiveEditor: !pinned,
      listFocus: focused, listSupportsMultiselect: true, listHasSelectionOrFocus: !!selection.length,
    };
    return entry => {
      // VS Code applies selection keys only to items inside the selection.
      const member = !entry || selected.has(entry.data.key);
      return menus.place(entry ? 'timeline/item/context' : 'timeline/title', {
        ...base, timelineItem: entry?.contextValue,
        listMultiSelection: member && multi, listDoubleSelection: member && double,
        timelineCanCompareSelection: member && comparable,
      });
    };
  }

  function snapshot(force = false) {
    entries.clear();
    for (const state of scope.sources.values()) {
      if (state.refreshing) continue;
      for (const entry of state.entries.values()) entries.set(entry.data.key, entry);
    }
    if (selection.some(key => key !== null && !entries.has(key))) selection = [];
    const selected = new Set(selection);
    const build = context();
    const tables = [build()];
    const single = new Map(), multi = new Map(), rows = {};
    for (const [key, entry] of entries) {
      const index = selection.length > 1 && selected.has(key) ? multi : single;
      if (!index.has(entry.contextValue)) index.set(entry.contextValue, tables.push(build(entry)) - 1);
      rows[key] = index.get(entry.contextValue);
    }
    const signature = JSON.stringify([selection, pinned, rows, tables]);
    if (signature !== previous) {
      previous = signature;
      token = randomUUID();
      last = { token, selection, pinned, rows, tables };
      return last;
    }
    if (force) return last;
  }

  function update(event) {
    if (!Array.isArray(event.selection) || !event.selection.every(key => key === null || entries.has(key))) return;
    selection = event.selection;
    pinned = !!event.pinned || !scope.uri;
    focused = !!event.focused;
  }

  // ExtHostTimeline resolves each handle for the receiving extension. Only
  // the provider gets the original item, other extensions get a frozen copy.
  function argument(event) {
    if (event.token !== token || !token || typeof event.command !== 'string') return;
    const item = event.key == null ? undefined : entries.get(event.key);
    if (event.key != null && !active(item)) return;
    if (!menus.enabledCommand(context()(item), event.command, 1)) return;
    const uri = scope.uri;
    if (!item) return [uri];
    const wrap = ({ handle, source }) => ({ $mid: MarshalledId.TimelineActionContext, handle, source, uri });
    let selected;
    if (selection.length > 1 && selection.includes(event.key)) {
      const items = selection.filter(key => key !== null).map(key => entries.get(key));
      if (!items.every(active)) return;
      selected = items.filter(entry => entry.source === item.source).map(wrap);
    }
    return [wrap(item), uri, item.source, selected];
  }

  return { snapshot, update, argument };
}
