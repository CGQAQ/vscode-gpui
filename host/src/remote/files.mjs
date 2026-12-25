// What the app asks about files of another computer. The answers are as small
// as they can be, because each may cross half of the world.
import { posix } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { URI } from 'vs/base/common/uri.js';
import { FileType, toFileSystemProviderErrorCode } from 'vs/platform/files/common/files.js';

/** How often a file may change while it is read. */
const TRIES = 3;

const value = ({ type, mtime, size }) => ({ type, mtime: Math.trunc(mtime), size });
const same = (a, b) => a.mtime === b.mtime && a.size === b.size;

/** The code of an error as VS Code names it, such as `EntryNotFound`. */
export const code = error => toFileSystemProviderErrorCode(error);

/** `tell` hears what changes, and why nobody can watch. */
export function createFiles(files, authority, tell = () => {}) {
  files.onDidChangeFile(changes => tell({ type: 'changed', changes: changes.map(({ type, resource }) => [type, resource.path]) }));
  files.onDidWatchError(text => tell({ type: 'unwatched', text }));
  const watched = new Map();
  const at = path => URI.from({ scheme: 'vscode-remote', authority, path });
  const missing = error => code(error) === 'EntryNotFound';
  const stat = path => files.stat(at(path));

  /** Make a folder with those around it. */
  async function folders(path) {
    const wanted = [];
    for (let folder = path; ; folder = posix.dirname(folder)) {
      try {
        const { type } = await stat(folder);
        if (type & FileType.Directory) break;
        throw new Error(`${folder} is not a folder`);
      } catch (error) {
        if (!missing(error) || folder === posix.dirname(folder)) throw error;
        wanted.unshift(folder);
      }
    }
    for (const folder of wanted) await files.mkdir(at(folder)).catch(error => {
      // Somebody else was faster.
      if (code(error) !== 'EntryExists') throw error;
    });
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
        const after = await stat(path);
        // A file such as those in /proc has no size and yet a text.
        if (same(before, after)) return { value: { ...value(after), size: content.byteLength }, content };
        before = after;
      }
      throw new Error('File changed while reading');
    },
    async write({ path, content, fresh, unlock }) {
      await folders(posix.dirname(path));
      const bytes = VSBuffer.wrap(content ?? Buffer.alloc(0)).buffer;
      await files.writeFile(at(path), bytes, { create: true, overwrite: !fresh, unlock: !!unlock, atomic: false });
      return { value: value(await stat(path)) };
    },
    async mkdir({ path, fresh }) {
      if (!fresh) return await folders(path), {};
      await folders(posix.dirname(path));
      await files.mkdir(at(path));
      return {};
    },
    async rename({ path, to }) {
      await folders(posix.dirname(to));
      await files.rename(at(path), at(to), { overwrite: false });
      return {};
    },
    async delete({ path }) {
      await files.delete(at(path), { recursive: true, useTrash: false, atomic: false });
      return {};
    },
  };
}
