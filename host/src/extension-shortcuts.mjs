import { KeybindingResolver } from 'vs/platform/keybinding/common/keybindingResolver.js';
import { shortcutKeys } from './shortcut-keys.mjs';

const platform = { darwin: 'mac', win32: 'win', linux: 'linux' }[process.platform];
const many = value => Array.isArray(value) ? value : value ? [value] : [];

/**
 * The shortcuts of all extensions. The last one that fits wins, in the order
 * of VS Code. A command with a minus takes keys away from other extensions
 * here, and from commands of the app in the window. `condition` gives the
 * whole condition of a shortcut, with that of its command.
 */
export function extensionShortcuts(extensions, condition) {
  const added = [], removals = [];
  for (const { contributes, isBuiltin, identifier } of extensions) {
    for (const [index, entry] of many(contributes?.keybindings).entries()) {
      if (typeof entry?.command !== 'string') continue;
      const key = shortcutKeys(entry[platform] ?? entry.key);
      if (!key) continue;
      const { command, args, when } = entry, removes = command.startsWith('-');
      (removes ? removals : added).push({
        id: removes ? command.slice(1) : command, key, args, when, owner: identifier?.value,
        removes: removes || undefined, weight: (isBuiltin ? 300 : 400) + index,
      });
    }
  }
  const gone = item => removals.some(({ id, key, when }) => id === item.id && (item.key + ' ').startsWith(key + ' ')
    && KeybindingResolver.whenIsEntirelyIncluded(condition(item), condition({ when })));
  const order = (a, b) => a.weight - b.weight || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
  return [...added.filter(item => !gone(item)).sort(order), ...removals].map(({ weight, ...item }) => item);
}
