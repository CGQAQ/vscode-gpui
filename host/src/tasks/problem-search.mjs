import { opendir, realpath } from 'node:fs/promises';
import { relative } from 'node:path';
import { isWithin } from '../workspace.mjs';
import { folderAround } from './computer.mjs';

// fileLocation: ["search", { include, exclude }] names directories, not
// globs. Only inspect workspace folders, after the task has been approved.
function directories(value, folder, layout, substitute, computer) {
  const paths = Array.isArray(value) ? value : [value];
  if (paths.length > 32) throw new Error('Task problem search accepts up to 32 directories per list');
  return paths.map(entry => {
    if (typeof entry !== 'string' || !entry || entry.length > 4096 || entry.includes('\0')) {
      throw new Error('Expected a directory in task problem search');
    }
    const path = computer.paths.resolve(folder, substitute(entry));
    if (!folderAround(layout, path, computer)) {
      throw new Error('Task problem search directories must be inside the workspace');
    }
    return path;
  });
}

/** Each entry of a folder. An alias has none. */
async function* entries(path, computer, files) {
  if (computer.far || computer.provided) return yield* await files.list(computer.uri(path));
  // Includes can contain a symlink, and directories can change after
  // their parent was inspected. Skip aliases before opening a directory.
  if (relative(path, await realpath(path))) return;
  for await (const entry of await opendir(path)) yield { name: entry.name, isFile: entry.isFile(), isDirectory: entry.isDirectory() };
}

// One lazy index per matcher and build. Visit direct files before descending
// into children, honoring include order for duplicate names. The index holds
// paths only. No reading file contents or following directory symlinks.
async function scan(include, exclude, warn, cancelled, computer, files, fold) {
  const index = new Map();
  const seen = new Set();
  const deadline = performance.now() + 2000;
  let count = 0, bytes = 0;
  const truncated = () => {
    warn(new Error('Task problem search reached its workspace scan limit. Narrow the include directories.'));
    return index;
  };
  for (const root of include) {
    const stack = [root];
    while (stack.length) {
      if (cancelled()) return index;
      if (performance.now() > deadline) return truncated();
      const path = stack.pop();
      if (seen.has(path) || exclude.some(dir => isWithin(dir, path, computer.paths))) continue;
      seen.add(path);
      const children = [];
      try {
        for await (const entry of entries(path, computer, files)) {
          if (cancelled()) return index;
          if (++count > 32768 || performance.now() > deadline) return truncated();
          if (!entry.isFile && !entry.isDirectory) continue;
          const full = computer.paths.join(path, entry.name);
          if (full.length > 4096) continue;
          bytes += Buffer.byteLength(full);
          if (bytes > 8 * 1024 * 1024) return truncated();
          if (entry.isDirectory) children.push(full);
          else {
            const name = fold(entry.name);
            if (!index.has(name)) index.set(name, []);
            index.get(name).push(full);
          }
        }
      } catch {
        // A directory may have been removed or become unreadable mid-build.
      }
      children.sort().reverse().forEach(child => stack.push(child));
    }
  }
  return index;
}

export function problemSearch(options = {}, folder, layout, substitute, warn, computer, files) {
  const fold = value => computer.platform === 'win32' ? value.toLowerCase() : value;
  const portable = value => fold(value.replaceAll('\\', '/'));
  if (!options || typeof options !== 'object' || Array.isArray(options)) {
    throw new Error('Expected include/exclude directories in task problem search');
  }
  const include = directories(options.include ?? folder, folder, layout, substitute, computer);
  const exclude = directories(options.exclude ?? [], folder, layout, substitute, computer);
  const key = JSON.stringify([include, exclude]);
  let index;
  return {
    reset() { index = undefined; },
    async find(file, snapshots, cancelled) {
      // Multiple patterns or build transitions in one output batch can
      // share the same traversal. Never retain the batch after publishing.
      if (!index) {
        index = snapshots.get(key);
        if (!index) {
          index = await scan(include, exclude, warn, cancelled, computer, files, fold);
          snapshots.set(key, index);
        }
      }
      // Some compilers emit a relative suffix, occasionally with a leading
      // slash or Windows separators. Match full components, so "a.c" never
      // matches "data.c".
      const suffix = portable(file).replace(/^(?:\.\/)+/, '');
      const candidates = index.get(suffix.split('/').at(-1));
      if (!candidates) return;
      if (!suffix.includes('/')) return candidates[0];
      const tail = suffix.startsWith('/') ? suffix : '/' + suffix;
      return candidates.find(path => {
        const name = portable(path);
        return name === suffix || name.endsWith(tail);
      });
    },
  };
}
