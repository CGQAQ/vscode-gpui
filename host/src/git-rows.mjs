// The window shows the rows of Git itself. Menus of extensions for them get
// what the resources of VS Code's own Git extension say about a file.
import { URI } from 'vs/base/common/uri.js';
import { say } from './words.mjs';

// By the numbers that the window has for them.
export const groups = [
  { id: 'index', label: 'Staged Changes', type: 1 }, { id: 'workingTree', label: say('Changes'), type: 2 },
  { id: 'merge', label: say('Merge Changes'), type: 0 }, { id: 'untracked', label: 'Untracked Changes', type: 3 },
];
const staged = { M: 0, A: 1, D: 2, R: 3, C: 4, T: 11 };
const others = { M: 5, D: 6, U: 7, A: 9, R: 10, T: 11, AU: 12, UA: 13, DU: 14, UD: 15, AA: 16, DD: 17, UU: 18 };

const provider = { scmProvider: 'git', scmProviderHasRootUri: true };
const kinds = groups.map(({ id }) => ({ ...provider, scmResourceGroup: id }));

export function gitRows(places) {
  const resource = ({ path, from, status }, { type }) => ({
    resourceUri: URI.file(path), original: URI.file(from ?? path), renameResourceUri: from ? URI.file(path) : undefined,
    resourceGroupType: type, type: (type === 1 ? staged : others)[status], letter: status,
  });
  const repository = root => ({ id: 'git', label: 'Git', rootUri: URI.file(root) });
  for (const name of ['scm/title', 'scm/sourceControl', 'scm/repository']) {
    places.add(name, ({ root }) => ({ values: provider, args: [repository(root)] })).fix([provider]);
  }
  places.add('scm/resourceGroup/context', ({ group, files }) => {
    const found = groups[group];
    return found && { values: kinds[group], args: [{ id: found.id, label: found.label,
      resourceStates: files.map(file => resource(file, found)) }] };
  }).fix(kinds);
  for (const name of ['scm/resourceState/context', 'scm/resourceFolder/context']) {
    places.add(name, ({ group, files }) => groups[group] && {
      values: kinds[group], args: files.map(file => resource(file, groups[group])) }).fix(kinds);
  }
}
