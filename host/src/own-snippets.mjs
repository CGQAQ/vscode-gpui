// Snippet files that belong to the user or to a folder of the workspace. Each
// one is read again after it changed, so a saved snippet works right away.
import { readdir, realpath, stat } from 'node:fs/promises';
import { basename, dirname, extname, join } from 'node:path';
import { SnippetSource } from 'vs/workbench/contrib/snippets/browser/snippetsFile.js';

const MAX_FILES = 256;

async function names(dir) {
  try {
    return (await readdir(dir)).sort();
  } catch {
    return [];
  }
}

// The user can link to files somewhere else. A folder that someone else made
// must not lead out of it, so nothing here follows its links.
async function userFiles(home) {
  const files = [];
  for (const name of await names(home)) {
    const extension = extname(name);
    if (extension !== '.json' && extension !== '.code-snippets') continue;
    const path = await realpath(join(home, name)).catch(() => undefined);
    if (!path) continue;
    const place = { id: name, root: dirname(path), parts: [basename(path)], path, kind: SnippetSource.User };
    files.push(extension === '.json'
      ? { ...place, source: 'User Snippet', languages: new Set([basename(name, extension)]) }
      : { ...place, source: 'Global User Snippet', languages: new Set(), global: true });
  }
  return files;
}

async function folderFiles(folder) {
  const root = await realpath(folder).catch(() => undefined);
  if (!root) return [];
  return (await names(join(root, '.vscode'))).filter(name => extname(name) === '.code-snippets').map(name => ({
    id: name, root, parts: ['.vscode', name], path: join(root, '.vscode', name),
    kind: SnippetSource.Workspace, source: 'Workspace Snippet', languages: new Set(), global: true,
  }));
}

/** Lists the files with their snippets. `load` reads one of them. */
export function createOwnSnippets({ home, folders }, load) {
  let known = new Map();
  return async () => {
    const found = await Promise.all([userFiles(home), ...folders().map(folderFiles)]);
    const next = new Map();
    await Promise.all(found.flat().slice(0, MAX_FILES).map(async file => {
      const info = await stat(file.path, { bigint: true }).catch(() => undefined);
      if (!info) return;
      const stamp = [info.dev, info.ino, info.size, info.mtimeNs].join(':');
      const old = known.get(file.path);
      next.set(file.path, old?.stamp === stamp ? old : { ...file, stamp, loaded: load(file).catch(() => []) });
    }));
    known = next;
    // The order of the folders, not of the answers of the disk.
    return found.flat().map(file => next.get(file.path)).filter(Boolean);
  };
}
