// Scripts for Node are debugged by an extension of this project. Someone can
// install the one of VS Code instead, or turn both off.
const id = 'ms-vscode.js-debug', own = 'gpui.javascript-debug';
const others = [id, id + '-nightly'];

/** Commands that other extensions, such as the one for npm, call to debug. */
export const needsScriptDebugger = command => command.startsWith('extension.js-debug.');

export function createScriptDebugger({ ask, execute }) {
  return async () => {
    const answer = await ask(1, 'Turn on the extension JavaScript Debugger to debug scripts.', {},
      [{ title: 'Show Extension', isCloseAffordance: false, handle: 0 }]);
    if (answer === 0) await execute('workbench.extensions.action.showExtensionsWithIds', [[own, id]]);
  };
}

/** The extensions that have nothing to do, with the `ids` of all that are on. */
export function uselessDebuggers(ids) {
  if (ids.some(name => others.includes(name))) return [own];
  // Auto Attach is a part of the debugger, and does nothing without it.
  return ids.includes(own) ? [] : ['vscode.debug-auto-launch'];
}
