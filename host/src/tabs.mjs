import { isAbsolute } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { URI } from 'vs/base/common/uri.js';
import { resource as known } from './diff-documents.mjs';
import { fileKey } from './texts.mjs';
import { TabInputKind as Input, TabModelOperationKind as Op } from 'vs/workbench/api/common/extHost.protocol.js';

const resource = path => isAbsolute(path) ? URI.file(path) : URI.parse(path, true);

// Upstream converts numeric ViewColumn values to zero-based columns and
// preserves the Beside sentinel. The default active group needs no hint.
export function targetColumn(position) {
  if (!Number.isSafeInteger(position)) return;
  if (position === -2 || position > 0x7fffffff) return -2;
  if (position >= 0) return position;
}

// A list can have thousands of files. Make its input once, not with every change
// of any tab.
const lists = new WeakMap();
function listInput(files) {
  const known = lists.get(files);
  if (known) return known;
  // Code - OSS leaves out what has only one side.
  const pairs = files.filter(sides => sides.every(Boolean)).map(sides => sides.map(resource));
  const input = { kind: Input.MultiDiffEditorInput,
    diffEditors: pairs.map(([original, modified]) => ({ kind: Input.TextDiffInput, original, modified })) };
  lists.set(files, input);
  return input;
}

function input({ kind, path, title, viewType, original, modified, uri, inputUri, files, merge }) {
  if (merge) {
    const [base, input1, input2, result] = merge.map(address => known(address));
    return { kind: Input.TextMergeInput, base, input1, input2, result };
  }
  switch (kind) {
    case 'changes':
      return listInput(files);
    case 'terminal':
      return { kind: Input.TerminalEditorInput };
    case 'virtual':
      return { kind: Input.TextInput, uri: URI.parse(uri, true) };
    case 'text':
      return { kind: Input.TextInput, uri: path ? resource(path) : URI.from({ scheme: 'untitled', path: title }) };
    case 'diff':
      return { kind: Input.TextDiffInput, original: resource(original), modified: resource(modified) };
    case 'notebookDiff':
      return { kind: Input.NotebookDiffInput, original: resource(original), modified: resource(modified), notebookType: viewType };
    case 'custom':
      return { kind: Input.CustomEditorInput, uri: resource(path), viewType };
    case 'notebook':
      if (inputUri) return { kind: Input.InteractiveEditorInput, uri: URI.parse(uri, true), inputBoxUri: URI.parse(inputUri, true) };
      return { kind: Input.NotebookInput, uri: uri ? URI.parse(uri, true) : resource(path), notebookType: viewType };
    case 'webview':
      // Match the internal editor type exposed by Code - OSS's WebviewViewTypeTransformer.
      return { kind: Input.WebviewEditorInput, viewType: 'mainThreadWebview-' + viewType };
    default:
      return { kind: Input.UnknownInput };
  }
}

// Title context menus target the primary (modified) resource of a diff.
export function tabResource(tab) {
  if (tab.kind === 'images') return resource(tab.modified);
  // A menu knows this tab without its files.
  if (tab.kind === 'changes') return tab.source ? URI.parse(tab.source, true) : URI.from({ scheme: 'multi-diff-editor', path: tab.id });
  if (tab.kind === 'searchEditor') return resource(tab.path ?? tab.text);
  const data = input(tab);
  return data.modified ?? data.result ?? data.uri;
}

function model({ tabs, active, groups, focused = 0 }) {
  const ids = new Set(tabs.map(tab => tab.id));
  if (ids.size !== tabs.length || tabs.some(tab => !tab.id)) throw new Error('Expected unique tab IDs');
  const layout = groups ?? [{ id: 1, active, indices: tabs.map((_, i) => i) }];
  const indices = layout.flatMap(group => group.indices);
  if (!layout.length || new Set(indices).size !== tabs.length ||
      indices.length !== tabs.length || indices.some(i => !Number.isInteger(i) || !tabs[i])) {
    throw new Error('Invalid editor group layout');
  }
  return layout.map((group, viewColumn) => {
    if (group.id !== viewColumn + 1 || (group.active !== -1 && !group.indices.includes(group.active))) {
      throw new Error('Invalid editor group');
    }
    return {
      // An empty pane can have focus without an active tab. Older snapshots
      // omit its zero-based column and default to the first group.
      groupId: group.id, viewColumn, isActive: active === -1 ? viewColumn === focused : group.indices.includes(active),
      tabs: group.indices.map((index, slot) => {
        const tab = tabs[index];
        return {
          id: tab.id, label: tab.title, input: input(tab), isActive: index === group.active,
          isDirty: !!tab.dirty, isPinned: slot < (group.pinned ?? 0), isPreview: group.preview === index,
        };
      }),
    };
  });
}

// The editor playground has one tab for several texts. Languages only look at
// the text of a tab when it opens, so another text there is another tab.
const turned = (old, tab) => tab.id === 'playground' && !isDeepStrictEqual(old.input, tab.input);

export function createTabs({ ext, request }) {
  const api = ext.ExtHostEditorTabs;
  let groups = model({ tabs: [], active: -1 }), front;
  const waiting = new Set();
  const has = id => groups.some(group => group.tabs.some(tab => tab.id === id));
  const apply = (groupId, kind, index, tabDto, oldIndex) =>
    api.$acceptTabOperation({ groupId, kind, index, tabDto, oldIndex });

  async function update({ groupId, tabs: current }, next, movedTab) {
    const hasActive = next.some(tab => tab.isActive);
    // A move toward the end otherwise looks like every intervening tab
    // moved toward the front. Notify observers about the requested tab.
    if (movedTab) {
      const from = current.findIndex(tab => tab.id === movedTab);
      const to = next.findIndex(tab => tab.id === movedTab);
      if (from >= 0 && to >= 0 && to < current.length && from !== to) {
        current.splice(to, 0, current.splice(from, 1)[0]);
        await apply(groupId, Op.TAB_MOVE, to, current[to], from);
      }
    }
    for (const [i, tab] of next.entries()) {
      if (current[i]?.id !== tab.id) {
        const oldIndex = current.findIndex(old => old.id === tab.id);
        if (oldIndex === -1) {
          current.splice(i, 0, tab);
          await apply(groupId, Op.TAB_OPEN, i, tab);
          continue;
        }
        current.splice(i, 0, current.splice(oldIndex, 1)[0]);
        await apply(groupId, Op.TAB_MOVE, i, current[i], oldIndex);
      }
      const previous = current[i];
      current[i] = tab;
      // Code - OSS derives every Tab.isActive from the group's one active id.
      // Activating a different tab implicitly clears the old one.
      if (hasActive && previous.isActive && !tab.isActive) previous.isActive = false;
      if (!isDeepStrictEqual(previous, tab)) await apply(groupId, Op.TAB_UPDATE, i, tab);
    }
  }

  async function sync(event) {
    const next = model(event);
    const focused = next.find(group => group.isActive);
    if (!focused) throw new Error('Unknown active editor group');
    // A Tab's group is immutable. Complete removals before moving a tab to
    // another group so no observer ever sees two tabs with the same id.
    for (const { groupId, tabs } of groups) {
      const kept = new Map(next[groupId - 1]?.tabs.map(tab => [tab.id, tab]));
      for (let i = tabs.length - 1; i >= 0; i--) {
        const tab = kept.get(tabs[i].id);
        if (!tab || turned(tabs[i], tab)) await apply(groupId, Op.TAB_CLOSE, i, tabs.splice(i, 1)[0]);
      }
    }
    // A full model update fires only onDidChangeTabGroups. Send it only
    // for splits and merges, then publish individual tab changes.
    if (groups.length !== next.length) {
      groups = next.map((group, i) => ({ ...group, tabs: groups[i]?.tabs ?? [] }));
      await api.$acceptEditorTabModel(groups);
    }
    for (const [i, group] of groups.entries()) await update(group, next[i].tabs, event.movedTab);
    if (!groups[focused.viewColumn].isActive) {
      for (const group of groups) group.isActive = group.groupId === focused.groupId;
      await api.$acceptTabGroupUpdate(groups[focused.viewColumn]);
    }
    front = event.tabs[event.active];
    for (const look of waiting) look();
  }

  /** Resolves when extensions know this tab, or when its page has closed again. */
  function appears(id, token) {
    if (has(id) || token.isCancellationRequested) return;
    const { promise, resolve } = Promise.withResolvers();
    const end = () => {
      clearTimeout(timer);
      closes.dispose();
      waiting.delete(look);
      resolve();
    };
    const look = () => { if (has(id)) end(); };
    // A busy computer can take a while to start the page.
    const timer = setTimeout(end, 5000);
    const closes = token.onCancellationRequested(end);
    waiting.add(look);
    return promise;
  }

  async function close(ids, preserveFocus, closeGroups = []) {
    if (!ids.length && !closeGroups.length) return true;
    if (ids.some(id => !groups.some(group => group.tabs.some(tab => tab.id === id)))) return false;
    const reply = await request({ type: 'closeTabs', ids: [...new Set(ids)], preserveFocus: !!preserveFocus,
      closeGroups: closeGroups.length ? closeGroups : undefined });
    return reply.ok;
  }

  return {
    active: () => groups.find(group => group.isActive)?.tabs.find(tab => tab.isActive),
    // The same as the window sent it.
    front: () => front,
    /** The file that the active editor of any kind shows. Of two sides it is the newer one. */
    activeFile() {
      const uri = front && tabResource(front);
      return uri && fileKey(uri);
    },
    isAnyDirty: () => groups.some(group => group.tabs.some(tab => tab.isDirty)),
    initialize: () => api.$acceptEditorTabModel(groups),
    sync, appears,
    service: {
      async $moveTab(tabId, index, viewColumn, preserveFocus) {
        if (!groups.some(group => group.tabs.some(tab => tab.id === tabId))) {
          throw new Error('Unknown editor tab ' + tabId);
        }
        if (!Number.isSafeInteger(index) || !Number.isSafeInteger(viewColumn)) {
          throw new Error('Invalid tab index or view column');
        }
        // Moves use a final zero-based index, not a gap before removing the
        // source. Resolve the destination and clamp against the live strip.
        const reply = await request({ type: 'moveTab', tabId, index,
          column: targetColumn(viewColumn) ?? -1, preserveFocus: !!preserveFocus });
        if (!reply.ok) throw new Error('Could not move editor tab ' + tabId);
      },
      $closeTab: close,
      $closeGroup(ids, preserveFocus) {
        if (ids.some(id => !groups.some(group => group.groupId === id))) return false;
        const target = groups.filter(group => ids.includes(group.groupId));
        // Explicitly closing a group also removes its pane when automatic
        // removal of the last tab's group is disabled.
        return close(target.flatMap(group => group.tabs.map(tab => tab.id)), preserveFocus,
          target.map(group => group.viewColumn));
      },
    },
  };
}
