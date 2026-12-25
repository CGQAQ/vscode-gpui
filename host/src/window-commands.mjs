import { URI } from 'vs/base/common/uri.js';
import { filePath } from './documents.mjs';
import { keyOf } from './texts.mjs';
import { ownAuthority } from './remote/authorities.mjs';

// The workbench opens the folder and asks for trust there. An extension only
// says which folder and which window.
function place({ forceNewWindow, forceReuseWindow }) {
  return forceNewWindow ? 'new' : forceReuseWindow ? 'same' : undefined;
}

/** A path of this computer, or the address of anything else. */
function anywhere(uri) {
  if (uri?.scheme === 'file') return filePath(uri);
  if (!uri?.scheme || uri.scheme === 'untitled' || (uri.scheme === 'vscode-remote' && !uri.authority)) throw new Error('Expected the address of a file or a folder');
  return keyOf(URI.revive(uri));
}

export const windowCommands = new Map([
  ['vscode.openFolder', (uri, options) => {
    const chosen = typeof options === 'boolean' ? { forceNewWindow: options } : options ?? {};
    if (!uri) return { op: 'pick', place: place(chosen) };
    const files = chosen.filesToOpen ?? [];
    if (!Array.isArray(files) || files.length > 100) throw new Error('Expected at most 100 files to open');
    return { op: 'open', paths: [anywhere(uri)], files: files.map(anywhere), place: place(chosen) };
  }],
  ['removeRootFolder', uri => ({ op: 'remove', paths: uri ? [anywhere(uri)] : [] })],
  ['vscode.removeFromRecentlyOpened', path => {
    const uri = typeof path !== 'string' ? path : /^[^:/?#]+:\/\//.test(path) ? URI.parse(path) : URI.file(path);
    return { op: 'forget', paths: uri?.scheme ? [anywhere(uri)] : [] };
  }],
  ['vscode.newWindow', options => {
    // Without a word about it, the new window stays on the computer of this one.
    const { reuseWindow, remoteAuthority = ownAuthority() } = options ?? {};
    if (remoteAuthority != null && typeof remoteAuthority !== 'string') throw new Error('Expected the name of a computer');
    return { op: 'new', place: reuseWindow ? 'same' : 'new', authority: remoteAuthority || undefined };
  }],
]);
