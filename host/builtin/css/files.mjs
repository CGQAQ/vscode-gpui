// Files that a stylesheet names, for links and suggestions. Nothing here reads
// what is in them, and nothing asks another computer.
import { readdir, stat } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { FileType } from 'vscode-css-languageservice';
import { URI, Utils } from 'vscode-uri';

const nothing = { type: FileType.Unknown, ctime: -1, mtime: -1, size: -1 };
const kind = entry => entry.isSymbolicLink() ? FileType.SymbolicLink : entry.isDirectory() ? FileType.Directory
  : entry.isFile() ? FileType.File : FileType.Unknown;

function pathOf(uri, host) {
  const url = new URL(uri);
  if (url.protocol !== 'file:' || (url.host && url.host !== host)) throw new Error('This is not a file on this computer');
  return fileURLToPath(url);
}

export const files = host => ({
  async stat(uri) {
    try {
      const info = await stat(pathOf(uri, host));
      return { type: kind(info), ctime: info.ctimeMs, mtime: info.mtimeMs, size: info.size };
    } catch { return nothing; }
  },
  async readDirectory(uri) {
    const entries = await readdir(pathOf(uri, host), { withFileTypes: true });
    return entries.map(entry => [entry.name, kind(entry)]);
  },
});

/** A path that starts with a slash belongs to the folder of the window. */
export const contextOf = (documentUri, folders) => ({
  resolveReference(path, base = documentUri) {
    const root = path[0] === '/' && folders.map(uri => uri.endsWith('/') ? uri : uri + '/').find(uri => documentUri.startsWith(uri));
    if (root) return root + path.slice(1);
    const uri = URI.parse(base);
    return Utils.resolvePath(uri.path.endsWith('/') ? uri : Utils.dirname(uri), path).toString(true);
  },
});
