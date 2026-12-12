import { join, relative, isAbsolute } from 'node:path';
import { statSync, watch, promises as fs } from 'node:fs';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellation } from 'vs/base/common/async.js';
import { URI } from 'vs/base/common/uri.js';
import { FileOperation } from 'vs/platform/files/common/files.js';
import { containingFolder } from './workspace.mjs';

// Only successful workbench actions produce workspace.onDid*Files. Raw
// filesystem notifications below independently feed createFileSystemWatcher.
// A folder operation has one URI pair regardless of the number of children.
function fileEvent({ operation, path, newPath }) {
  if (!isAbsolute(path) || (operation === 'rename' && !isAbsolute(newPath))) {
    throw new Error('File operations require absolute paths');
  }
  const uri = URI.file(path);
  switch (operation) {
    case 'create': return [FileOperation.CREATE, { target: uri }];
    case 'delete': return [FileOperation.DELETE, { target: uri }];
    case 'rename': return [FileOperation.MOVE, { source: uri, target: URI.file(newPath) }];
    default: throw new Error('Unsupported file operation ' + operation);
  }
}

export function fileOperation(ext, event) {
  const [kind, pair] = fileEvent(event);
  return ext.ExtHostFileSystemEventService.$onDidRunFileOperation(kind, [pair]);
}

// Keep the participant asynchronous. A listener may itself request information
// from the UI, so the main document and result queue must continue to drain.
export async function fileParticipants(ext, operations, timeout = 5000) {
  const groups = [];
  for (const operation of operations) {
    if (operation.replaced) continue;
    const [kind, pair] = fileEvent(operation);
    if (groups.at(-1)?.kind !== kind) groups.push({ kind, pairs: [] });
    groups.at(-1).pairs.push(pair);
  }
  const source = new CancellationTokenSource();
  const timer = setTimeout(() => source.cancel(), timeout);
  const names = new Set(), edits = [];
  try {
    for (const { kind, pairs } of groups) {
      const result = await raceCancellation(ext.ExtHostFileSystemEventService
        .$onWillRunFileOperation(kind, pairs, timeout, source.token), source.token);
      // Late replies cannot add edits to an operation that has already continued.
      if (source.token.isCancellationRequested) return;
      if (!result?.edit?.edits?.length) continue;
      for (const name of result.extensionNames) names.add(name);
      edits.push(...result.edit.edits);
    }
    if (edits.length) return { edits, names: [...names].join(', ') };
  } finally {
    clearTimeout(timer);
    source.dispose();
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
