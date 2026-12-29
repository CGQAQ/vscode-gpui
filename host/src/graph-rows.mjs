// What extensions add to the Graph and to the list of repositories of Git. The
// window sends the rows, because it reads the repositories itself.
import { URI } from 'vs/base/common/uri.js';
import { say } from './words.mjs';

const provider = { scmProvider: 'git', scmProviderHasRootUri: true };
const item = 'scm/historyItem/context', ref = 'scm/historyItemRef/context';
// The groups with the pictures that VS Code's Git extension gives them.
const groups = {
  branches: { name: say('Branches'), icon: 'git-branch', supportsFolders: true },
  stashes: { name: 'Stashes', icon: 'git-stash', supportsFolders: false },
  tags: { name: say('Tags'), icon: 'tag', supportsFolders: true },
  worktrees: { name: say('Worktrees'), icon: 'worktree', supportsFolders: false },
};
const icons = { branches: 'git-branch', 'remote branches': 'cloud', tags: 'tag' };

export function graphRows(places) {
  const repository = root => ({ id: 'git', label: 'Git', rootUri: URI.file(root) });
  const commit = ({ references = [], ...rest }) => ({ ...rest,
    references: references.map(entry => ({ ...entry, icon: { id: icons[entry.category] } })) });
  const artifact = ({ icon, ...rest }) => ({ ...rest, icon: { id: icon } });

  /** One menu for each command, with the names of the commit that it fits. */
  function named(names) {
    const found = new Map();
    for (const { id, name, category } of names) {
      for (const entry of places.entries(ref, { ...provider, scmHistoryItemRef: id })) {
        if (entry.children || !(entry.visible & entry.enabled & 1)) continue;
        if (!found.has(entry.id)) found.set(entry.id, { ...entry, id: undefined, alt: undefined, children: [] });
        found.get(entry.id).children.push({ ...entry, id: places.within(ref, entry.id, id), title: name, group: category, order: 0, alt: undefined });
      }
    }
    return [...found.values()];
  }

  places.add('scm/repositories/title', () => ({ values: {}, args: [] })).fix([{}]);
  places.add('scm/history/title', ({ root }) => ({ values: provider, args: [repository(root)] })).fix([provider]);
  places.add(item, ({ root, item, current }) => item && {
    values: { ...provider, scmHistoryItemHasCurrentHistoryItemRef: !!current },
    args: [repository(root), commit(item)], more: () => named(item.references ?? []),
  }).fix([false, true].map(current => ({ ...provider, scmHistoryItemHasCurrentHistoryItemRef: current })));
  places.add(ref, ({ root, item }, id) => item?.references?.some(entry => entry.id === id) ? {
    values: { ...provider, scmHistoryItemRef: id }, args: [repository(root), commit(item), id],
  } : undefined);
  const kinds = Object.keys(groups);
  places.add('scm/artifactGroup/context', ({ root, group }) => Object.hasOwn(groups, group) ? {
    values: { ...provider, scmArtifactGroup: group },
    args: [repository(root), artifact({ id: group, ...groups[group] })],
  } : undefined).fix(kinds.map(group => ({ ...provider, scmArtifactGroup: group })));
  // Two for each group: the second is for the branch or the tag that is checked out.
  const scope = (group, current) => ({ ...provider, scmArtifactGroupId: group, scmArtifactIsHistoryItemRef: current });
  places.add('scm/artifact/context', ({ root, group, item, current }) => item && Object.hasOwn(groups, group) ? {
    values: scope(group, !!current), args: [repository(root), artifact(item)],
  } : undefined).fix(kinds.flatMap(group => [scope(group, false), scope(group, true)]));
}
