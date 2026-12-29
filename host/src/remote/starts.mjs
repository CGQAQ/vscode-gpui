// Where programs of extensions start in a window with a folder of another
// computer. The window starts them there, and never on this computer.
import { isAbsolute, posix } from 'node:path';
import { raceTimeout } from 'vs/base/common/async.js';
import { URI } from 'vs/base/common/uri.js';
import { firstFolder, namedFolder, workspaceName } from '../workspace.mjs';

// The window asks for the shells as soon as it is connected.
const PATIENCE = 20000;

/** The folder as an address, or as a text that counts from the first folder of the window. */
export function startThere({ authority, workspace }, cwd) {
  if (cwd && typeof cwd === 'object') {
    const uri = URI.revive(cwd);
    // VS Code would open a terminal of this computer.
    if (uri.scheme !== 'vscode-remote' || uri.authority !== authority) throw new Error('A window with a folder of another computer can only open terminals there.');
    return uri.toString();
  }
  return (cwd ?? '').replace(/\$\{(workspaceFolder|workspaceFolderBasename|workspaceRoot)(?::([^}]+))?}/g, (_, key, name) => {
    const root = name ? namedFolder(workspace, name, uri => uri.path) : firstFolder(workspace).path;
    return key === 'workspaceFolderBasename' ? posix.basename(root) : root;
  });
}

/** A folder that the window told, as VS Code gives it to extensions. */
export const toldFolder = path => path?.startsWith('vscode-remote:') ? URI.parse(path, true) : path ?? undefined;

/**
 * The folders of a window that has them on another computer. Extensions see them, and so does what starts
 * programs. Whatever works with the disk gets a workspace without folders, because it would look for them on this one.
 */
export function workspaceThere({ remote, folder, layout }, id) {
  if (remote === undefined) return;
  const { folders = folder ? [folder] : [], file } = layout ?? {};
  const configuration = !file ? null : isAbsolute(file) ? URI.file(file) : URI.parse(file, true);
  return {
    id, configuration, name: workspaceName(configuration?.path, folders),
    folders: folders.map(({ uri, name }, index) => ({ uri: URI.parse(uri, true), name, index })),
    start: URI.from({ scheme: 'vscode-remote', authority: remote, path: '/' }),
  };
}

/** The shell that new terminals have. In a window for another computer, whoever needs it waits until the window knows it. */
export function usualShell(isThere) {
  let shell;
  const known = Promise.withResolvers();
  return {
    tell(value) {
      shell = value;
      if (value) known.resolve();
    },
    async wait() {
      if (isThere) await raceTimeout(known.promise, PATIENCE);
      if (!shell && isThere) throw new Error('The shells of the other computer are not known yet. Try again.');
      return shell;
    },
  };
}
