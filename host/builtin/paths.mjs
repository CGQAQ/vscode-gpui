import { readdir, stat } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { FileType } from 'vscode-css-languageservice';

const kind = entry => entry.isDirectory() ? FileType.Directory : entry.isFile() ? FileType.File
  : entry.isSymbolicLink() ? FileType.SymbolicLink : FileType.Unknown;

/** Names of files for the paths in a page or a stylesheet. Reads no file. */
export const files = {
  async readDirectory(uri) {
    const entries = await readdir(fileURLToPath(uri), { withFileTypes: true });
    return entries.slice(0, 5000).map(entry => [entry.name, kind(entry)]);
  },
  async stat(uri) {
    const found = await stat(fileURLToPath(uri));
    return { type: kind(found), ctime: found.ctimeMs, mtime: found.mtimeMs, size: found.size };
  },
};

/** What a page or a stylesheet refers to. `root` is the folder for a path with a slash in front. */
export function resolve(value, base, root) {
  try {
    if (root && /^\/(?!\/)/.test(value) && base.startsWith('file:')) {
      return new URL(value.slice(1), root.endsWith('/') ? root : root + '/').href;
    }
    return new URL(value, base).href;
  } catch { return undefined; }
}

/** Links lead to files and websites, not to `data:` or a module of Sass. */
export const opens = target => /^(?:https?|file):/.test(target);

/** The same for names of files. Asking for them must not lead to another computer. */
export function nearby(doc, root) {
  return {
    resolveReference(value, base) {
      const target = resolve(value, base, root);
      const url = target && new URL(target);
      if (url?.protocol === 'file:' && base.startsWith('file:') && url.host === new URL(doc.uri).host) return target;
    },
  };
}
