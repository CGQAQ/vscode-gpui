// Snippet files that belong to the user or to a folder of the workspace. Each
// one is read again after it changed, so a saved snippet works right away.
import { readdir, realpath, stat } from 'node:fs/promises';
import { basename, dirname, extname, join } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { DisposableStore } from 'vs/base/common/lifecycle.js';
import { isEqualOrParent } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { SnippetSource } from 'vs/workbench/contrib/snippets/browser/snippetsFile.js';
import { say } from './words.mjs';

const MAX_FILES = 256, MAX_SIZE = 2 * 1024 * 1024, PATIENCE = 1000;
const workspaceFile = { kind: SnippetSource.Workspace, source: say('Workspace Snippet'), languages: new Set(), global: true };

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
      ? { ...place, source: say('User Snippet'), languages: new Set([basename(name, extension)]) }
      : { ...place, source: say('Global User Snippet'), languages: new Set(), global: true });
  }
  return files;
}

async function folderFiles(folder) {
  const root = await realpath(folder).catch(() => undefined);
  if (!root) return [];
  return (await names(join(root, '.vscode'))).filter(name => extname(name) === '.code-snippets').map(name => ({
    ...workspaceFile, id: name, root, parts: ['.vscode', name], path: join(root, '.vscode', name),
  }));
}

/**
 * The files in folders that aren't on this computer. Nobody asks for them again until `files`
 * says that one has changed, because that would take a while with each letter.
 */
function filesThere(load) {
  const known = new Map();
  async function read(files, dir) {
    const { children = [] } = await files.resolve(dir).catch(() => ({}));
    const found = children.filter(({ name, isFile, isSymbolicLink }) => isFile && !isSymbolicLink && extname(name) === '.code-snippets');
    return found.sort((a, b) => a.name < b.name ? -1 : 1).slice(0, MAX_FILES).map(({ name, resource }) => {
      const file = { ...workspaceFile, id: name, path: resource.toString(),
        read: async () => (await files.readFile(resource, { limits: { size: MAX_SIZE } })).value.toString() };
      return { ...file, loaded: load(file).catch(() => []) };
    });
  }
  function follow(files, folder) {
    const dir = URI.joinPath(folder, '.vscode'), following = new DisposableStore();
    let found, last = [];
    const again = () => { found = undefined; };
    following.add(files.watch(dir, { recursive: false, excludes: [] }));
    following.add(files.onDidFilesChange(event => { if (event.affects(dir)) again(); }));
    following.add(files.onDidRunOperation(({ resource }) => { if (isEqualOrParent(resource, dir)) again(); }));
    return {
      stop: () => following.dispose(),
      /** Suggestions don't wait for a slow computer, or for one that is away. They use what was there before. */
      async get() {
        const asked = found ??= read(files, dir).then(list => last = list);
        return Promise.race([asked, delay(PATIENCE, undefined, { ref: false }).then(() => last)]);
      },
    };
  }
  return async ({ files, folders }) => {
    const names = new Set(folders.map(String));
    for (const [name, entry] of known) {
      if (names.has(name)) continue;
      entry.stop();
      known.delete(name);
    }
    return Promise.all(folders.map(folder => {
      const name = folder.toString();
      if (!known.has(name)) known.set(name, follow(files, folder));
      return known.get(name).get();
    }));
  };
}

/**
 * Lists the files with their snippets. `load` reads one of them. `there` has the folders that
 * aren't on this computer, and the service for their files.
 */
export function createOwnSnippets({ home, folders, there = () => ({ folders: [] }) }, load) {
  let known = new Map();
  const listThere = filesThere(load);
  return async () => {
    const [more, ...found] = await Promise.all([listThere(there()), userFiles(home), ...folders().map(folderFiles)]);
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
    return [...found.flat().map(file => next.get(file.path)).filter(Boolean), ...more.flat()];
  };
}
