// Where programs of extensions start in a window with a folder of another
// computer. The window starts them there, and never on this computer.
import { posix } from 'node:path';
import { raceTimeout } from 'vs/base/common/async.js';
import { URI } from 'vs/base/common/uri.js';

// The window asks for the shells as soon as it is connected.
const PATIENCE = 20000;

/** The folder as an address, or as a text that counts from the folder of the window. */
export function startThere({ authority, folder }, cwd) {
  if (cwd && typeof cwd === 'object') {
    const uri = URI.revive(cwd);
    // VS Code would open a terminal of this computer.
    if (uri.scheme !== 'vscode-remote' || uri.authority !== authority) throw new Error('A window with a folder of another computer can only open terminals there.');
    return uri.toString();
  }
  const root = folder ? URI.parse(folder.uri, true).path : '/';
  return (cwd ?? '').replace(/\$\{(workspaceFolder|workspaceFolderBasename|workspaceRoot)(?::([^}]+))?}/g, (_, key, name) => {
    if (name && name !== folder?.name) throw new Error('Unknown workspace folder: ' + name);
    return key === 'workspaceFolderBasename' ? posix.basename(root) : root;
  });
}

/** A folder that the window told, as VS Code gives it to extensions. */
export const toldFolder = path => path?.startsWith('vscode-remote:') ? URI.parse(path, true) : path ?? undefined;

/** The folder of the window for parts that run something. All others see a window without a folder of this computer. */
export function workspaceThere({ remote, folder }) {
  if (remote === undefined) return;
  const start = folder ? URI.parse(folder.uri, true) : URI.from({ scheme: 'vscode-remote', authority: remote, path: '/' });
  return { name: folder?.name ?? '', configuration: null, folders: folder ? [{ uri: start, name: folder.name, index: 0 }] : [], start };
}

/** The shell over there that new terminals have. Whoever needs it waits until the window knows it. */
export function usualShellThere() {
  let shell;
  const known = Promise.withResolvers();
  return {
    tell(value) {
      shell = value;
      known.resolve();
    },
    async wait() {
      await raceTimeout(known.promise, PATIENCE);
      if (!shell) throw new Error('The shells of the other computer are not known yet. Try again.');
      return shell;
    },
  };
}
