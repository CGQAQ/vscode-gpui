// All files of a group in one tab, as Code - OSS shows them. The list follows
// its group for as long as the tab is open, also after a restart.
import { isDeepStrictEqual } from 'node:util';
import { comparePaths } from 'vs/base/common/comparers.js';
import { URI } from 'vs/base/common/uri.js';

const scheme = 'scm-multi-diff-source';

function parse(source) {
  try {
    const { repositoryUri, groupId } = JSON.parse(URI.parse(source).query);
    return { repositoryUri, groupId };
  } catch { return {}; }
}

// Without both sides there is nothing to compare.
export const isCompared = item => item.sides.some(Boolean);

const compared = group => group.items.filter(isCompared).sort((a, b) => comparePaths(a.uri.fsPath, b.uri.fsPath));
const entry = ({ uri, sides: [original, modified] }) => ({ original, modified, open: uri.toString() });

export function createScmLists({ providers, open, send }) {
  // The addresses of lists in tabs, with the files that the window knows.
  let followed = new Map();

  function find({ repositoryUri, groupId }) {
    for (const provider of providers.values()) {
      if (!provider.root || provider.root.toString() !== repositoryUri) continue;
      for (const group of provider.groups.values()) if (group.id === groupId) return { provider, group };
    }
  }

  function update() {
    for (const [source, list] of followed) {
      const found = find(list);
      if (!found) continue;
      const files = compared(found.group).map(entry);
      if (isDeepStrictEqual(files, list.files)) continue;
      list.files = files;
      send({ type: 'multiDiffFiles', source, files });
    }
  }

  function follow(tabs) {
    const next = new Map();
    for (const { kind, source } of tabs) {
      if (kind === 'changes' && source?.startsWith(scheme + ':')) next.set(source, followed.get(source) ?? parse(source));
    }
    followed = next;
    update();
  }

  function show({ provider, group }, { title = `${provider.label}: ${group.label}`, item, preserveFocus } = {}) {
    const items = compared(group);
    const at = items.indexOf(item);
    const query = JSON.stringify({ repositoryUri: provider.root.toString(), groupId: group.id });
    return open({ title, source: URI.from({ scheme, query }).toString(), files: items.map(entry),
      reveal: at < 0 ? undefined : [at, null], preserveFocus });
  }

  function command({ title, repositoryUri, resourceGroupId } = {}) {
    const root = URI.revive(repositoryUri);
    // Code - OSS has no list without a folder either.
    if (!root) return;
    const found = find({ repositoryUri: root.toString(), groupId: resourceGroupId });
    if (!found) throw new Error(`No source control has the group "${resourceGroupId}"`);
    return show(found, { title: String(title ?? '') });
  }

  return { update, follow, show, commands: new Map([['_workbench.openScmMultiDiffEditor', command]]) };
}
