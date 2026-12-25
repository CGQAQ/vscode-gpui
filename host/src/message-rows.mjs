// `scm/inputBox`: a button in the field for the message of a commit. Its
// command gets a token, and stops when the user presses the button again.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { groups as gitGroups } from './git-rows.mjs';
import { scope } from './scm-menus.mjs';

export const inputBox = 'scm/inputBox';
/** In the order of VS Code. The window names the files by its own numbers. */
const order = ['merge', 'index', 'workingTree', 'untracked'];
const git = root => ({ id: 'git', root: URI.file(root ?? '/') });

export function messageRows({ places, providers, send }) {
  // By the field: the number of a provider, or nothing for the one of Git.
  const running = new Map();
  places.add(inputBox, ({ handle, root, files = [] }) => {
    const p = handle == null ? git(root) : providers.get(handle);
    return p && {
      values: scope(p),
      args: [p.root, handle == null
        ? order.map(id => ({ resourceGroupId: id, resources: (files[gitGroups.findIndex(group => group.id === id)] ?? []).map(file => URI.file(file)) }))
        : [...p.groups.values()].map(({ id, items }) => ({ resourceGroupId: id, resources: items.map(({ uri }) => uri) })),
      running.get(handle)?.token],
    };
  }).fix([scope(git())]);

  return async function run({ command, target = {} }) {
    const { handle } = target;
    const tell = on => send({ type: 'messageAction', handle, running: on });
    const old = running.get(handle);
    if (old) return old.cancel();
    const source = new CancellationTokenSource();
    running.set(handle, source);
    tell(true);
    try { await places.run({ place: inputBox, command, target }); }
    finally {
      source.dispose();
      running.delete(handle);
      tell(false);
    }
  };
}
