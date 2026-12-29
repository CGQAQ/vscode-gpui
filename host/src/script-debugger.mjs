// Scripts for Node are debugged by an extension of this project. Someone can
// install the one of VS Code instead, or turn both off.
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { say } from './words.mjs';

const id = 'ms-vscode.js-debug', own = 'gpui.javascript-debug';
const others = [id, id + '-nightly'];
// The same for the page that shows profiles.
const table = 'ms-vscode.vscode-js-profile-table', ownTable = 'gpui.javascript-profiles';

/** Commands that other extensions, such as the one for npm, call to debug. */
export const needsScriptDebugger = command => command.startsWith('extension.js-debug.');

export function createScriptDebugger({ ask, execute }) {
  return async () => {
    const answer = await ask(1, 'Turn on the extension JavaScript Debugger to debug scripts.', {},
      [{ title: say('Show Extension'), isCloseAffordance: false, handle: 0 }]);
    if (answer === 0) await execute('workbench.extensions.action.showExtensionsWithIds', [[own, id]]);
  };
}

/** The debugger of this project also debugs pages in browser tabs. */
export function lendTabs(extensions, tabs) {
  const debug = extensions.find(({ identifier, isBuiltin }) => isBuiltin && identifier.value.toLowerCase() === own);
  if (debug) createRequire(join(debug.extensionLocation.fsPath, 'extension.cjs'))('./tabs.cjs').tabs = tabs;
}

/** The extensions that have nothing to do, with the `ids` of all that are on. */
export function uselessDebuggers(ids) {
  const tables = ids.includes(table) ? [ownTable] : [];
  if (ids.some(name => others.includes(name))) return [own, ...tables];
  // Auto Attach is a part of the debugger, and does nothing without it.
  return ids.includes(own) ? tables : ['vscode.debug-auto-launch', ...tables];
}
