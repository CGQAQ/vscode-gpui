// What the app asks about files of another computer. The answers are as small
// as they can be, because each may cross half of the world. Extensions that
// provide files get the same questions.
import { VSBuffer } from 'vs/base/common/buffer.js';
import { dirname, isEqual, isEqualOrParent, joinPath } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import {
  createFileSystemProviderError, FilePermission, FileSystemProviderCapabilities as Caps, FileSystemProviderErrorCode as Code, FileType, toFileSystemProviderErrorCode,
} from 'vs/platform/files/common/files.js';
import { say } from '../words.mjs';

/** How often a file may change while it is read. */
const TRIES = 3;
/** So long a whole file stays, because players ask for one part after the other. */
const KEPT = 30_000;

const value = ({ type, mtime, size, permissions }) => ({ type, mtime: Math.trunc(mtime), size, ...permissions && { permissions } });
const same = (a, b) => a.mtime === b.mtime && a.size === b.size;

/** The code of an error as VS Code names it, such as `EntryNotFound`. */
export const code = error => toFileSystemProviderErrorCode(error);

/** `tell` hears what changes, and why nobody can watch. */
export const createFiles = (files, authority, tell) => createAnswers(files, {
  at: path => URI.from({ scheme: 'vscode-remote', authority, path }), nameOf: uri => uri.path,
}, tell);

/**
 * `at` turns a name that the app knows into a URI, and `nameOf` does the
 * opposite. Not every extension has times that are `steady`.
 */
export function createAnswers(files, { at, nameOf, steady = true }, tell = () => {}) {
  files.onDidChangeFile(changes => tell({ type: 'changed', changes: changes.map(({ type, resource }) => [type, nameOf(resource)]) }));
  files.onDidWatchError?.(text => tell({ type: 'unwatched', text }));
  const watched = new Map();
  const missing = error => code(error) === 'EntryNotFound';
  const stat = path => files.stat(at(path));

  /** The file that the last part came from, if only all of it can be read. */
  let last, timer;
  files.onDidChangeFile(() => { last = undefined; });
  function whole(path, { mtime, size }) {
    if (last?.path !== path || steady && !same(last, { mtime, size })) {
      const now = last = { path, mtime, size, content: files.readFile(at(path), {}) };
      now.content.catch(() => { if (last === now) last = undefined; });
    }
    clearTimeout(timer);
    timer = setTimeout(() => { last = undefined; }, KEPT);
    timer.unref?.();
    return last.content;
  }

  /** Make a folder with those around it. */
  async function folders(uri) {
    const wanted = [];
    for (let folder = uri; ; folder = dirname(folder)) {
      try {
        const { type } = await files.stat(folder);
        if (type & FileType.Directory) break;
        throw new Error(`${folder.path} is not a folder`);
      } catch (error) {
        if (!missing(error) || isEqual(folder, dirname(folder))) throw error;
        wanted.unshift(folder);
      }
    }
    for (const folder of wanted) await files.mkdir(folder).catch(error => {
      // Somebody else was faster.
      if (code(error) !== 'EntryExists') throw error;
    });
  }

  const exists = uri => files.stat(uri).then(() => true, error => {
    if (missing(error)) return false;
    throw error;
  });

  /** Not every extension looks itself whether somebody may change a file. */
  async function writable(uri) {
    const { permissions } = steady ? {} : await files.stat(uri).catch(() => ({}));
    if (permissions & FilePermission.Readonly) throw createFileSystemProviderError(say`Unable to modify read-only file '${uri.path}'`, Code.NoPermissions);
  }

  /** Let `run` put `from` in the place of `to`. VS Code checks and deletes the same before it. */
  async function replace(from, to, overwrite, run) {
    if (isEqual(from, to)) return;
    // Only the case of a name changes, and both are one file there.
    const sameFile = !(files.capabilities & Caps.PathCaseSensitive) && from.toString().toLowerCase() === to.toString().toLowerCase();
    if (sameFile) return run();
    if (isEqualOrParent(to, from)) throw new Error(say`Unable to move/copy when source '${from.path}' is parent of target '${to.path}'.`);
    let old;
    if (await exists(to)) {
      if (!overwrite) throw createFileSystemProviderError(say`Unable to move/copy '${from.path}' because target '${to.path}' already exists at destination.`, Code.FileExists);
      if (isEqualOrParent(from, to)) throw new Error(say`Unable to move/copy '${from.path}' into '${to.path}' since a file would replace the folder it is contained in.`);
      await files.stat(from);
      if ((await files.stat(to)).type & FileType.File) old = await files.readFile(to, {});
      await files.delete(to, { recursive: true, useTrash: false, atomic: false });
    } else await folders(dirname(to));
    try {
      await run();
    } catch (error) {
      // The old file comes back if nothing has taken its place.
      if (old && !await exists(to).catch(() => true)) await files.writeFile(to, old, { create: true, overwrite: false, unlock: false, atomic: false }).catch(() => {});
      throw error;
    }
  }

  async function copy(from, to) {
    if (files.capabilities & Caps.FileFolderCopy) return files.copy(from, to, { overwrite: false });
    if (!((await files.stat(from)).type & FileType.Directory)) {
      return files.writeFile(to, await files.readFile(from, {}), { create: true, overwrite: false, unlock: false, atomic: false });
    }
    await files.mkdir(to);
    for (const [name] of await files.readdir(from)) await copy(joinPath(from, name), joinPath(to, name));
  }

  return {
    /** Watch these folders and files, and nothing else. */
    async watch({ wanted }) {
      const all = new Map(wanted.map(one => [JSON.stringify(one), one]));
      for (const [key, one] of watched) if (!all.has(key)) {
        one.dispose();
        watched.delete(key);
      }
      for (const [key, { path, recursive, excludes }] of all)
        if (!watched.has(key)) watched.set(key, files.watch(at(path), { recursive, excludes }));
      return {};
    },
    async stat({ path }) { return { value: value(await stat(path)) }; },
    async list({ path }) { return { value: await files.readdir(at(path)) }; },
    async read({ path, limit }) {
      let before = await stat(path);
      for (let i = 0; i < TRIES; i++) {
        if (!(before.type & FileType.File) || before.size > limit) return { value: value(before) };
        const content = await files.readFile(at(path), {});
        if (!steady) return { value: { ...value(before), size: content.byteLength }, content };
        const after = await stat(path);
        // A file such as those in /proc has no size and yet a text.
        if (same(before, after)) return { value: { ...value(after), size: content.byteLength }, content };
        before = after;
      }
      throw new Error('File changed while reading');
    },
    /** At most `count` bytes. A place below zero counts from the end. */
    async part({ path, at: from, count }) {
      const found = await stat(path);
      if (!(found.type & FileType.File)) throw createFileSystemProviderError(`'${path}' is not a file`, Code.FileIsADirectory);
      const start = size => Math.min(size, from < 0 ? Math.max(0, size + from) : from);
      if (!(files.capabilities & Caps.FileOpenReadWriteClose)) {
        const all = await whole(path, found), first = start(all.byteLength);
        return { value: { ...value(found), size: all.byteLength }, content: all.subarray(first, first + count) };
      }
      const first = start(found.size), content = new Uint8Array(Math.min(count, found.size - first));
      const handle = await files.open(at(path), { create: false });
      let got = 0;
      try {
        while (got < content.length) {
          const more = await files.read(handle, first + got, content, got, content.length - got);
          if (!more) break;
          got += more;
        }
      } finally {
        await files.close(handle);
      }
      return { value: value(found), content: content.subarray(0, got) };
    },
    async write({ path, content, fresh, unlock }) {
      await folders(dirname(at(path)));
      await writable(at(path));
      const bytes = VSBuffer.wrap(content ?? Buffer.alloc(0)).buffer;
      await files.writeFile(at(path), bytes, { create: true, overwrite: !fresh, unlock: !!unlock, atomic: false });
      return { value: value(await stat(path)) };
    },
    async mkdir({ path, fresh }) {
      if (!fresh) return await folders(at(path)), {};
      await folders(dirname(at(path)));
      await files.mkdir(at(path));
      return {};
    },
    async rename({ path, to, overwrite }) {
      await replace(at(path), at(to), overwrite, () => files.rename(at(path), at(to), { overwrite: false }));
      return {};
    },
    async copy({ path, to, overwrite }) {
      await replace(at(path), at(to), overwrite, () => copy(at(path), at(to)));
      return {};
    },
    async delete({ path }) {
      await writable(at(path));
      await files.delete(at(path), { recursive: true, useTrash: false, atomic: false });
      return {};
    },
  };
}
