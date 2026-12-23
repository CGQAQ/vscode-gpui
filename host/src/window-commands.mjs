import { filePath } from './documents.mjs';

// The workbench opens the folder and asks for trust there. An extension only
// says which folder and which window.
function place({ forceNewWindow, forceReuseWindow }) {
  return forceNewWindow ? 'new' : forceReuseWindow ? 'same' : undefined;
}

function local(uri) {
  if (uri?.scheme !== 'file') throw new Error('Code GPUI opens local folders only');
  return filePath(uri);
}

export const windowCommands = new Map([
  ['vscode.openFolder', (uri, options) => {
    const chosen = typeof options === 'boolean' ? { forceNewWindow: options } : options ?? {};
    if (!uri) return { op: 'pick', place: place(chosen) };
    const files = chosen.filesToOpen ?? [];
    if (!Array.isArray(files) || files.length > 100) throw new Error('Expected at most 100 files to open');
    return { op: 'open', paths: [local(uri)], files: files.map(local), place: place(chosen) };
  }],
  ['vscode.newWindow', options => ({ op: 'new', place: options?.reuseWindow ? 'same' : 'new' })],
]);
