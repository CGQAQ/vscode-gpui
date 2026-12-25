// Where programs of extensions start in a window with a folder of another
// computer. The window starts them there, and never on this computer.
import { posix } from 'node:path';
import { URI } from 'vs/base/common/uri.js';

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
