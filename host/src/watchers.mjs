import { join, relative, isAbsolute } from 'node:path';
import { statSync, watch, promises as fs } from 'node:fs';
import { URI } from 'vs/base/common/uri.js';
import { FileOperation } from 'vs/platform/files/common/files.js';
import { containingFolder } from './workspace.mjs';

// Only successful workbench actions produce workspace.onDid*Files. Raw
// filesystem notifications below independently feed createFileSystemWatcher.
// A folder operation has one URI pair regardless of the number of children.
export function fileOperation(ext, { operation, path, newPath }) {
  const service = ext.ExtHostFileSystemEventService;
  if (!isAbsolute(path) || (operation === 'rename' && !isAbsolute(newPath))) {
    throw new Error('File operations require absolute paths');
  }
  const uri = URI.file(path);
  switch (operation) {
    case 'create': return service.$onDidRunFileOperation(FileOperation.CREATE, [{ target: uri }]);
    case 'delete': return service.$onDidRunFileOperation(FileOperation.DELETE, [{ target: uri }]);
    case 'rename': return service.$onDidRunFileOperation(FileOperation.MOVE, [{ source: uri, target: URI.file(newPath) }]);
    default: throw new Error('Unsupported file operation ' + operation);
  }
}

// Some sandboxed macOS sessions deny FSEvents. Keep a bounded polling
// fallback for small local projects, yielding between filesystem operations.
function poll(folder, recursive, onEvent, log) {
  let previous;
  let timer;
  let closed = false;
  async function scan() {
    const snapshot = new Map();
    async function visit(dir) {
      for (const entry of await fs.readdir(dir, { withFileTypes: true })) {
        if (closed || snapshot.size >= 5000) return;
        if (['.git', 'node_modules', 'target'].includes(entry.name)) continue;
        const path = join(dir, entry.name);
        const info = await fs.lstat(path).catch(() => null);
        if (!info) continue;
        snapshot.set(path, info.mtimeMs);
        if (recursive && entry.isDirectory()) await visit(path);
      }
    }
    await visit(folder);
    if (closed) return;
    if (previous) {
      for (const [path, stamp] of snapshot) {
        if (!previous.has(path)) onEvent('rename', relative(folder, path));
        else if (previous.get(path) !== stamp) onEvent('change', relative(folder, path));
      }
      for (const path of previous.keys()) {
        if (!snapshot.has(path)) onEvent('rename', relative(folder, path));
      }
    }
    previous = snapshot;
    timer = setTimeout(() => scan().catch(log), 750);
    timer.unref();
  }
  scan().catch(log);
  return () => { closed = true; clearTimeout(timer); };
}

// String globs already subscribe to the workspace in ExtHostFileSystemEventService.
// Watch outside folders separately and let the upstream dispatcher filter globs.
export function createWatchers({ folders, ext, log }) {
  const watches = new Map();
  function start(folder, recursive, session) {
    const started = Date.now();
    const pending = new Map();
    const created = new Set();
    let timer;
    function flush() {
      timer = undefined;
      const events = { session, created: [], changed: [], deleted: [] };
      for (const [path, kind] of pending) {
        const info = statSync(path, { throwIfNoEntry: false });
        const uri = URI.file(path);
        if (!info) {
          created.delete(path);
          events.deleted.push(uri);
        } else if (!created.has(path) && (kind === 'rename' || info.birthtimeMs > started)) {
          if (created.size >= 50000) created.delete(created.values().next().value);
          created.add(path);
          events.created.push(uri);
        } else {
          events.changed.push(uri);
        }
      }
      pending.clear();
      ext.ExtHostFileSystemEventService.$onFileEvent(events).catch(log);
    }
    const onEvent = (kind, name) => {
      if (!name || /(^|\/)\.git(\/|$)/.test(name)) return;
      const path = join(folder, name);
      if (session === undefined && folders.length > 1 && containingFolder(folders, path)?.uri.fsPath !== folder) return;
      if (pending.get(path) !== 'rename') pending.set(path, kind);
      timer ??= setTimeout(() => {
        try { flush(); } catch (error) { log(error); }
      }, 40);
    };
    let stop;
    const fallback = error => {
      log('Directory watch unavailable (' + error.code + ') for ' + folder + ', using bounded polling');
      stop = poll(folder, recursive, onEvent, log);
    };
    try {
      const watcher = watch(folder, { persistent: false, recursive }, onEvent);
      stop = () => watcher.close();
      watcher.once('error', fallback);
    } catch (error) {
      fallback(error);
    }
    return () => { clearTimeout(timer); stop(); };
  }
  for (const folder of folders) start(folder.uri.fsPath, true);
  return {
    $watch(_id, session, resource, options) {
      const uri = URI.revive(resource);
      if (uri.scheme !== 'file') return;
      if (containingFolder(folders, uri.fsPath)) return;
      const dispose = start(uri.fsPath, !!options.recursive, session);
      if (dispose) watches.set(session, dispose);
    },
    $unwatch(session) {
      watches.get(session)?.();
      watches.delete(session);
    },
  };
}
