// The menu behind the name of the computer in the status bar.
import { getRemoteName } from 'vs/platform/remote/common/remoteHosts.js';
import { ownAuthority } from './authorities.mjs';

export const remoteMenu = 'statusBar/remoteIndicator';
// As remoteIndicator.ts has it: a kind, a number, a computer and any name.
const valid = /^(remote|virtualfs)_\d\d_[a-z][a-z0-9+.-]*_.*$/;

/** `titles` has the title of each command with its category, and `names` without it. */
export function remoteEntries(entries, titles, names, authority = ownAuthority()) {
  const prefix = authority && getRemoteName(authority);
  // The kind and the number take ten characters.
  const isOwn = ({ group }) => group.startsWith('remote_') && group.startsWith(prefix + '_', 10);
  // Array.sort keeps the order inside of a group.
  return entries.filter(({ group }) => valid.test(group)).sort((a, b) => isOwn(b) - isOwn(a) || a.group.localeCompare(b.group))
    .map(({ id, visible }) => {
      const full = titles.get(id) ?? id, title = names.get(id)?.name ?? full;
      const category = full.endsWith(': ' + title) ? full.slice(0, -title.length - 2) : undefined;
      return { id, visible, title, category };
    });
}
