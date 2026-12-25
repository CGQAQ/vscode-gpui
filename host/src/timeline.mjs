import { isAbsolute } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { basename } from 'vs/base/common/resources.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { TimelineTriggerKind } from 'vs/workbench/contrib/timeline/common/timeline.js';
import { timelineMenus } from './timeline-menus.mjs';
import { codicon } from './extensions.mjs';
import { keyOf } from './texts.mjs';

export const timelineCommands = new Set(['timeline.focus', 'files.openTimeline', 'timeline.refresh',
  'timeline.toggleFollowActiveEditor', 'timeline.showWorkspaceTimeline']);
const MAX = 2000;
const clean = (text, size) => typeof text === 'string' ? text.replace(/[\x00-\x1f\x7f]/g, ' ').trim().slice(0, size) : '';

// File and workspace providers can share an id. Keep their cursors, caches,
// cancellation and actions independent. Commands never cross the native pipe.
export function createTimeline({ ext, send, activate, execute, read, dispatch, log, menus }) {
  const files = new Map(), workspace = new Map();
  let current, sequence = 0, timer, excluded = new Set();
  function publish() {
    if (!current || timer) return;
    timer = setTimeout(() => {
      timer = undefined;
      if (!current) return;
      const items = [];
      let loading = false, more = false, until;
      for (const state of current.sources.values()) {
        loading ||= !!state.request;
        more ||= !state.request && state.cursor !== undefined;
        if (state.until !== undefined) until = Math.max(until ?? state.until, state.until);
        // Keep labels in place while refreshing. The old commands have
        // already been released by the extension host.
        for (const { data } of state.entries.values()) {
          items.push(state.refreshing ? { ...data, action: undefined } : data);
        }
      }
      items.sort((a, b) => b.timestamp - a.timestamp);
      const sources = [...current.registry.values()].map(({ id, label }) => [id, clean(label, 256) || id]);
      send({ type: 'timeline', id: current.id, loading, more, until, items, sources, workspace: !!workspace.size || undefined, menus: current.menu?.snapshot(true) });
    }, 0);
  }

  function refreshMenus() {
    if (timer || !current?.menu) return;
    const menus = current.menu.snapshot();
    if (menus) send({ type: 'timelineMenus', id: current.id, menus });
  }

  function cancel(state) {
    state.request?.dispose(true);
    state.request = undefined;
  }

  async function load(state, more = false, triggerKind = TimelineTriggerKind.Automatic) {
    const { id, label } = state.provider;
    const cursor = more ? state.cursor : undefined;
    const limit = more ? current.pageSize : Math.max(current.pageSize, state.entries.size);
    cancel(state);
    const request = state.request = new CancellationTokenSource();
    state.refreshing = !more;
    if (!more) {
      state.cursors.clear();
      state.cursor = undefined;
    }
    publish();
    try {
      const result = await ext.ExtHostTimeline.$getTimeline(id, current.uri,
        { cursor, limit, triggerKind, resetCache: !more, cacheResults: true }, request.token);
      if (state.request !== request) return;
      if (!more) state.entries.clear();
      for (const item of result?.items ?? []) {
        if (state.entries.size >= MAX) break;
        if (!Number.isSafeInteger(item.timestamp) || Math.abs(item.timestamp) > 8640000000000000) continue;
        const title = clean(item.label, 512) || (item.resourceUri && clean(basename(URI.revive(item.resourceUri)), 512));
        if (!title) continue;
        const description = clean(item.description, 256);
        const detail = clean(item.tooltip?.value ?? item.tooltip ?? item.accessibilityInformation?.label, 1024);
        const date = new Date(item.timestamp).toLocaleString();
        const tooltip = [detail || title, description, label, date].filter(Boolean).join(' • ');
        const command = item.command;
        const key = ++sequence;
        const action = command?.id ? key : undefined;
        const icon = item.themeIcon && codicon('$(' + item.themeIcon.id + ')');
        const resource = item.resourceUri && URI.revive(item.resourceUri);
        const data = { key, label: title, description, tooltip, timestamp: item.timestamp, action,
          comparable: !!resource, resource: resource && keyOf(resource), ...icon };
        state.entries.set(item.handle, { command, data, state, handle: item.handle, source: id,
          contextValue: item.contextValue, resource });
      }
      const next = result?.cursor;
      if (typeof next === 'string' && next && !state.cursors.has(next) && state.cursors.size < MAX && state.entries.size < MAX) {
        state.cursors.add(next);
        state.cursor = next;
      } else state.cursor = undefined;
    } catch (error) {
      if (state.request === request) {
        if (!more) state.entries.clear();
        log('Timeline provider ' + id + ' failed: ' + (error?.message ?? error));
      }
    } finally {
      if (state.request === request) {
        request.dispose();
        state.request = undefined;
        state.refreshing = false;
        const times = [...state.entries.values()].map(entry => entry.data.timestamp);
        state.until = state.cursor !== undefined && times.length ? Math.min(...times) : undefined;
        publish();
      }
    }
  }

  function add(provider) {
    const { id, scheme } = provider;
    if (current.uri && ![scheme].flat().some(s => s === '*' || s === current.uri.scheme)) return;
    const state = { provider, entries: new Map(), cursors: new Set() };
    current.sources.set(id, state);
    if (!excluded.has(id)) dispatch(load(state));
  }
  /** Rows of these sources aren't wanted. Nobody asks for them either. */
  function exclude(sources) {
    const before = excluded;
    excluded = new Set(sources);
    for (const [id, state] of current.sources) {
      if (excluded.has(id) === before.has(id)) continue;
      cancel(state);
      state.entries.clear();
      state.cursor = state.until = undefined;
      state.refreshing = false;
      if (!excluded.has(id)) dispatch(load(state));
    }
    publish();
  }

  function register(registry, provider) {
    registry.set(provider.id, provider);
    if (current?.registry === registry) return add(provider);
    // The title can offer the timeline of the workspace now.
    if (registry === workspace) publish();
    refreshMenus();
  }
  function unregister(registry, id) {
    registry.delete(id);
    if (registry === workspace) publish();
    if (current?.registry !== registry) return refreshMenus();
    const state = current.sources.get(id);
    if (!state) return;
    current.sources.delete(id);
    cancel(state);
    publish();
  }
  function change(registry, id, uris) {
    if (current?.registry !== registry) return;
    if (uris && !uris.some(uri => URI.revive(uri).toString() === current.uri.toString())) return;
    const state = current.sources.get(id);
    if (state && !excluded.has(id)) dispatch(load(state));
  }
  // Two rows as [older, newer] with the versions that their URIs show.
  function compare(keys) {
    if (!Array.isArray(keys) || keys.length !== 2) return;
    const all = [...current.sources.values()].flatMap(state => state.refreshing ? [] : [...state.entries.values()]);
    const pair = keys.map(key => all.find(entry => entry.data.key === key));
    if (!pair.every(entry => entry?.resource)) return;
    const title = pair.map(({ resource, data }) => `${basename(resource)} (${data.label})`).join(' ↔ ');
    const valid = () => pair.every(({ state, handle }, i) =>
      !state.refreshing && current?.sources.get(state.provider.id) === state && state.entries.get(handle) === pair[i]);
    dispatch(execute('vscode.diff', [...pair.map(entry => entry.resource), title], valid));
  }
  // The text of one row, for a comparison with a row that only the window knows.
  async function text(key) {
    const { id } = current;
    const entry = [...current.sources.values()].flatMap(state => state.refreshing ? [] : [...state.entries.values()])
      .find(entry => entry.data.key === key);
    if (!entry?.resource) return;
    const { resource, data } = entry;
    const reply = { type: 'timelineText', id, key, uri: resource.toString(), name: basename(resource), label: data.label };
    try {
      send({ ...reply, ...await read(resource) });
    } catch (error) {
      send({ ...reply, error: String(error?.message ?? error) });
    }
  }
  function clear() {
    clearTimeout(timer);
    timer = undefined;
    if (current) for (const state of current.sources.values()) cancel(state);
    current = undefined;
  }

  return {
    service: {
      $registerTimelineProvider: provider => register(files, provider),
      $unregisterTimelineProvider: id => unregister(files, id),
      $emitTimelineChangeEvent: (id, uris) => change(files, id, uris),
      $registerWorkspaceTimelineProvider: provider => register(workspace, provider),
      $unregisterWorkspaceTimelineProvider: id => unregister(workspace, id),
      $emitWorkspaceTimelineChangeEvent: id => change(workspace, id),
    },
    refreshMenus,
    menuArguments(event) {
      if (current && current.id === event.id) return current.menu?.argument(event);
    },
    handle(event) {
      const { op, id, path, forWorkspace, action } = event;
      if (op === 'observe') {
        clear();
        if (!forWorkspace && !(path && isAbsolute(path))) return;
        const registry = forWorkspace ? workspace : files;
        excluded = new Set(event.excluded);
        const pageSize = Number.isSafeInteger(event.pageSize) && event.pageSize > 0 ? Math.min(event.pageSize, MAX) : 50;
        current = { id, pageSize, uri: forWorkspace ? undefined : URI.file(path), registry, sources: new Map() };
        if (menus.hasTimeline) {
          current.pinned = !!forWorkspace || !!event.pinned;
          current.focused = !!event.focused;
          current.menu = timelineMenus(current, menus, workspace);
        }
        dispatch(activate('onView:timeline'));
        for (const provider of registry.values()) add(provider);
        publish();
        return;
      }
      if (!current || current.id !== id) return;
      if (op === 'context') {
        current.menu?.update(event);
        return refreshMenus();
      }
      if (op === 'compare') return compare(event.keys);
      if (op === 'exclude') return exclude(event.sources);
      if (op === 'read') return void text(event.key);
      if (op === 'refresh' || op === 'more') publish();
      for (const [id, state] of current.sources) {
        if (excluded.has(id)) continue;
        if (op === 'refresh') dispatch(load(state, false, TimelineTriggerKind.Invoke));
        if (op === 'more' && !state.request && state.cursor !== undefined) dispatch(load(state, true));
        if (op === 'open' && !state.refreshing && Number.isSafeInteger(action)) {
          for (const [key, entry] of state.entries) {
            if (entry.data.action !== action) continue;
            const valid = () => !state.refreshing && current?.sources.get(state.provider.id) === state
              && state.entries.get(key) === entry;
            dispatch(execute(entry.command.id, entry.command.arguments, valid));
            return;
          }
        }
      }
    },
    shutdown: clear,
  };
}
