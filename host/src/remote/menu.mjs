// The menu behind the name of the computer in the status bar.
import { getRemoteName } from 'vs/platform/remote/common/remoteHosts.js';
import { ownAuthority, ownScheme } from './authorities.mjs';

export const remoteMenu = 'statusBar/remoteIndicator';
// As remoteIndicator.ts has it: a kind, a number, a computer and any name.
const valid = /^(remote|virtualfs)_\d\d_[a-z][a-z0-9+.-]*_.*$/;

/** `titles` has the title of each command with its category, and `names` without it. */
export function remoteEntries(entries, titles, names, authority = ownAuthority(), scheme = ownScheme()) {
  const [kind, place] = authority ? ['remote', getRemoteName(authority)] : ['virtualfs', scheme];
  // The number takes four characters.
  const isOwn = ({ group }) => place !== undefined && group.startsWith(kind + '_') && group.startsWith(place + '_', kind.length + 4);
  // Array.sort keeps the order inside of a group.
  return entries.filter(({ group }) => valid.test(group)).sort((a, b) => isOwn(b) - isOwn(a) || a.group.localeCompare(b.group))
    .map(({ id, visible }) => {
      const full = titles.get(id) ?? id, title = names.get(id)?.name ?? full;
      const category = full.endsWith(': ' + title) ? full.slice(0, -title.length - 2) : undefined;
      return { id, visible, title, category };
    });
}
