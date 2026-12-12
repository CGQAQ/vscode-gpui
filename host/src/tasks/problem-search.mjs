import { opendir, realpath } from 'node:fs/promises';
import { join, relative, resolve } from 'node:path';
import { containingFolder, isWithin } from '../workspace.mjs';

// fileLocation: ["search", { include, exclude }] names directories, not
// globs. Only inspect workspace folders, after the task has been approved.
function directories(value, folder, layout, substitute) {
  const paths = Array.isArray(value) ? value : [value];
  if (paths.length > 32) throw new Error('Task problem search accepts up to 32 directories per list');
  return paths.map(entry => {
    if (typeof entry !== 'string' || !entry || entry.length > 4096 || entry.includes('\0')) {
      throw new Error('Expected a directory in task problem search');
    }
    const path = resolve(folder, substitute(entry));
    if (!containingFolder(layout.folders, path)) {
      throw new Error('Task problem search directories must be inside the workspace');
    }
    return path;
  });
}

const fold = value => process.platform === 'win32' ? value.toLowerCase() : value;
const portable = value => fold(value.replaceAll('\\', '/'));

// One lazy index per matcher and build. Visit direct files before descending
// into children, honoring include order for duplicate names. The index holds
// paths only. No reading file contents or following directory symlinks.
async function scan(include, exclude, warn, cancelled) {
  const index = new Map();
  const seen = new Set();
  const deadline = performance.now() + 2000;
  let entries = 0, bytes = 0;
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
      if (seen.has(path) || exclude.some(dir => isWithin(dir, path))) continue;
      seen.add(path);
      const children = [];
      try {
        // Includes can contain a symlink, and directories can change after
        // their parent was inspected. Skip aliases before opening a directory.
        if (relative(path, await realpath(path))) continue;
        for await (const entry of await opendir(path)) {
          if (cancelled()) return index;
          if (++entries > 32768 || performance.now() > deadline) return truncated();
          if (!entry.isFile() && !entry.isDirectory()) continue;
          const full = join(path, entry.name);
          if (full.length > 4096) continue;
          bytes += Buffer.byteLength(full);
          if (bytes > 8 * 1024 * 1024) return truncated();
          if (entry.isDirectory()) children.push(full);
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

export function problemSearch(options = {}, folder, layout, substitute, warn) {
  if (!options || typeof options !== 'object' || Array.isArray(options)) {
    throw new Error('Expected include/exclude directories in task problem search');
  }
  const include = directories(options.include ?? folder, folder, layout, substitute);
  const exclude = directories(options.exclude ?? [], folder, layout, substitute);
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
          index = await scan(include, exclude, warn, cancelled);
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
