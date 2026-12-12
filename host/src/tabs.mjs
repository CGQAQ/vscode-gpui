import { isAbsolute } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { URI } from 'vs/base/common/uri.js';
import { TabInputKind as Input, TabModelOperationKind as Op } from 'vs/workbench/api/common/extHost.protocol.js';

const resource = path => isAbsolute(path) ? URI.file(path) : URI.parse(path, true);
const groupId = 1;

function input({ kind, path, title, viewType, original, modified }) {
  switch (kind) {
    case 'text':
      return { kind: Input.TextInput, uri: path ? resource(path) : URI.from({ scheme: 'untitled', path: title }) };
    case 'diff':
      return { kind: Input.TextDiffInput, original: resource(original), modified: resource(modified) };
    case 'custom':
      return { kind: Input.CustomEditorInput, uri: resource(path), viewType };
    case 'notebook':
      return { kind: Input.NotebookInput, uri: resource(path), notebookType: viewType };
    case 'webview':
      // Match the internal editor type exposed by Code - OSS's WebviewViewTypeTransformer.
      return { kind: Input.WebviewEditorInput, viewType: 'mainThreadWebview-' + viewType };
    default:
      return { kind: Input.UnknownInput };
  }
}

export function createTabs({ ext, request }) {
  const api = ext.ExtHostEditorTabs;
  const current = [];

  // A full model update fires only onDidChangeTabGroups. Granular operations
  // preserve Tab identity and notify onDidChangeTabs for the affected tabs.
  async function sync({ tabs, active }) {
    const ids = new Set(tabs.map(tab => tab.id));
    if (ids.size !== tabs.length || tabs.some(tab => !tab.id)) throw new Error('Expected unique tab IDs');
    const next = tabs.map((tab, index) => ({
      id: tab.id, label: tab.title, input: input(tab), isActive: index === active,
      isDirty: !!tab.dirty, isPinned: false, isPreview: false,
    }));
    const apply = (kind, index, tabDto, oldIndex) =>
      api.$acceptTabOperation({ groupId, kind, index, tabDto, oldIndex });

    for (let i = current.length - 1; i >= 0; i--) {
      if (!ids.has(current[i].id)) await apply(Op.TAB_CLOSE, i, current.splice(i, 1)[0]);
    }
    for (const [i, tab] of next.entries()) {
      if (current[i]?.id !== tab.id) {
        const oldIndex = current.findIndex(old => old.id === tab.id);
        if (oldIndex === -1) {
          current.splice(i, 0, tab);
          await apply(Op.TAB_OPEN, i, tab);
          continue;
        }
        current.splice(i, 0, current.splice(oldIndex, 1)[0]);
        await apply(Op.TAB_MOVE, i, current[i], oldIndex);
      }
      const previous = current[i];
      current[i] = tab;
      // Code - OSS derives every Tab.isActive from the group's one active id.
      // Activating a different tab implicitly clears the old one.
      if (next[active] && previous.isActive && !tab.isActive) previous.isActive = false;
      if (!isDeepStrictEqual(previous, tab)) await apply(Op.TAB_UPDATE, i, tab);
    }
  }

  async function close(ids, preserveFocus) {
    if (!ids.length) return true;
    if (ids.some(id => !current.some(tab => tab.id === id))) return false;
    const reply = await request({ type: 'closeTabs', ids: [...new Set(ids)], preserveFocus: !!preserveFocus });
    return reply.ok;
  }

  return {
    initialize: () => api.$acceptEditorTabModel([{ groupId, viewColumn: 0, isActive: true, tabs: [] }]),
    sync,
    service: {
      $closeTab: close,
      $closeGroup: (groups, preserveFocus) => groups.includes(groupId) && close(current.map(tab => tab.id), preserveFocus),
    },
  };
}
