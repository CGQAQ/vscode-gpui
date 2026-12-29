// The computer that the tasks of a window run on. A window can have a folder of
// another one. All paths of tasks go through this, so that none of them ever
// means a file or a program of this computer by mistake.
import { existsSync } from 'node:fs';
import { mkdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import nodePath, { dirname, posix, win32 } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { URI } from 'vs/base/common/uri.js';
import { replaceFile } from '../replace-file.mjs';
import { fileUri, keyOf } from '../texts.mjs';
import { isWithin } from '../workspace.mjs';

/** The one that this program runs on. */
export const here = {
  far: false, paths: nodePath,
  get platform() { return process.platform; },
  has: uri => uri.scheme === 'file',
  path: uri => uri.fsPath,
  uri: path => URI.file(path),
  fileOf: key => key,
};

/** Another one. Its programs know its paths, and the window its addresses. */
export function thereAt(authority) {
  const isWindows = () => there.platform === 'win32';
  const there = {
    // Its extension host tells the system before any task runs.
    far: true, platform: 'linux',
    get paths() { return isWindows() ? win32 : posix; },
    has: uri => uri.scheme === 'vscode-remote' && uri.authority === authority,
    path: ({ path }) => isWindows() ? path.replace(/^\/(?=[a-z]:)/i, '').replaceAll('/', '\\') : path,
    uri(path) {
      const text = isWindows() ? path.replaceAll('\\', '/') : path;
      return URI.from({ scheme: 'vscode-remote', authority, path: text.startsWith('/') ? text : '/' + text });
    },
    /** The path of a file that the window names. Those of this computer have none. */
    fileOf(key) {
      const uri = key ? fileUri(key) : undefined;
      return uri && there.has(uri) ? there.path(uri) : undefined;
    },
  };
  return there;
}

/**
 * This computer, for the folders of extensions. They are on no disk, so only
 * extensions can start something for them. They get paths without the scheme.
 */
export function forProvided(workspace) {
  const folders = () => workspace.folders.map(({ uri }) => uri);
  const provided = {
    far: false, provided: true, paths: posix,
    get platform() { return process.platform; },
    has: ({ scheme, authority }) => folders().some(uri => uri.scheme === scheme && uri.authority === authority),
    path: ({ path }) => path,
    uri(path) {
      const around = folders().filter(uri => isWithin(uri.path, path, posix)).sort((a, b) => b.path.length - a.path.length);
      return (around[0] ?? folders()[0]).with({ path });
    },
    /** Files of this computer can be open as well. */
    fileOf(key) {
      const uri = key ? fileUri(key) : undefined;
      return uri?.scheme === 'file' ? uri.fsPath : uri && provided.has(uri) ? uri.path : undefined;
    },
  };
  return provided;
}

/** The folder around a file. The nearest one counts. */
export function folderAround({ folders }, path, computer) {
  const around = folders.filter(folder => isWithin(computer.path(folder.uri), path, computer.paths));
  return around.sort((a, b) => computer.path(b.uri).length - computer.path(a.uri).length)[0];
}

export const isLocal = key => fileUri(key).scheme === 'file';

/** The files that have tasks, by the names that the window has for them. */
export function taskFiles(files) {
  const all = {
    async exists(key) { return isLocal(key) ? existsSync(key) : files().exists(fileUri(key)); },
    /** The text, or nothing if there is no such file. */
    async read(key) {
      if (!isLocal(key)) return await all.exists(key) ? (await files().readFile(fileUri(key))).value.toString() : undefined;
      try {
        return await readFile(key, 'utf8');
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
    },
    async write(key, text) {
      if (!isLocal(key)) return void await files().writeFile(fileUri(key), VSBuffer.fromString(text));
      const temp = key + '.' + randomUUID();
      await mkdir(dirname(key), { recursive: true });
      const mode = existsSync(key) ? (await stat(key)).mode : undefined;
      try {
        await writeFile(temp, text, { flag: 'wx', mode });
        await replaceFile(temp, key);
      } finally {
        await rm(temp, { force: true });
      }
    },
    /** What is in a folder of another computer: names, and whether each is a folder or a file. */
    async list(uri) {
      const { children = [] } = await files().resolve(uri);
      return children.filter(child => !child.isSymbolicLink).map(({ name, isFile, isDirectory }) => ({ name, isFile, isDirectory }));
    },
    async isFile(uri) {
      if (uri.scheme === 'file') return (await stat(uri.fsPath)).isFile();
      return (await files().stat(uri)).isFile;
    },
  };
  return all;
}

/** How the window names the file with the tasks of a folder. */
export const tasksOf = folder => keyOf(URI.joinPath(folder, '.vscode', 'tasks.json'));
