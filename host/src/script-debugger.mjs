// Scripts for Node are debugged by an extension that VS Code brings along.
// Here a user installs it. Until then, its commands say what is missing.
const id = 'ms-vscode.js-debug';

/** Commands that other extensions, such as the one for npm, call to debug. */
export const needsScriptDebugger = command => command.startsWith('extension.js-debug.');

export function createScriptDebugger({ ask, execute }) {
  return async () => {
    const answer = await ask(1, 'Install the extension JavaScript Debugger to debug scripts.', {},
      [{ title: 'Show Extension', isCloseAffordance: false, handle: 0 }]);
    if (answer === 0) await execute('workbench.extensions.action.showExtensionsWithIds', [[id]]);
  };
}

/** Auto Attach is a part of that debugger, and does nothing without it. */
export const withoutDebugger = ids =>
  ids.some(name => name === id || name === id + '-nightly') ? [] : ['vscode.debug-auto-launch'];
