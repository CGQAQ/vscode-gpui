import { join, relative, isAbsolute } from 'node:path';
import { existsSync, statSync, watch, promises as fs } from 'node:fs';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellation } from 'vs/base/common/async.js';
import { URI } from 'vs/base/common/uri.js';
import { extUri, extUriIgnorePathCase } from 'vs/base/common/resources.js';
import { FileChangeType, FileOperation, FileSystemProviderCapabilities } from 'vs/platform/files/common/files.js';
import { parseWatcherPatterns } from 'vs/platform/files/common/watcher.js';
import { containingFolder } from './workspace.mjs';
import { fileUri } from './texts.mjs';
import { matcher, watchedPaths } from './watched-paths.mjs';
import { apart } from './whole-edits.mjs';

// Only successful workbench actions produce workspace.onDid*Files. Raw
// filesystem notifications below independently feed createFileSystemWatcher.
// A folder operation has one URI pair regardless of the number of children.
function fileEvent({ operation, path, newPath }) {
  const isFull = path => isAbsolute(path) || fileUri(path).scheme !== 'file';
  if (!isFull(path) || (operation === 'rename' && !isFull(newPath))) {
    throw new Error('File operations require absolute paths');
  }
  const uri = fileUri(path);
  switch (operation) {
    case 'create': return [FileOperation.CREATE, { target: uri }];
    case 'delete': return [FileOperation.DELETE, { target: uri }];
    case 'rename': return [FileOperation.MOVE, { source: uri, target: fileUri(newPath) }];
    default: throw new Error('Unsupported file operation ' + operation);
  }
}

export function fileOperation(ext, event) {
  // Explorer batches are homogeneous. Preserve one change event per user
  // action, including exact URI pairs for listeners interested in moves.
  const files = (event.operations ?? [event]).map(fileEvent);
  const kind = files[0][0];
  if (files.some(([type]) => type !== kind)) throw new Error('Mixed file operation batch');
  return ext.ExtHostFileSystemEventService.$onDidRunFileOperation(kind, files.map(([, pair]) => pair));
}

/** Operations of one kind that follow each other are one event. */
export function fileGroups(operations) {
  const groups = [];
  for (const operation of operations) {
    if (operation.replaced) continue;
    const [kind, pair] = fileEvent(operation);
    if (groups.at(-1)?.kind !== kind) groups.push({ kind, pairs: [] });
    groups.at(-1).pairs.push(pair);
  }
  return groups;
}

// Keep the participant asynchronous. A listener may itself request information
// from the UI, so the main document and result queue must continue to drain.
export async function fileParticipants(ext, groups, timeout, progress) {
  if (!timeout) return;
  const names = new Set(), edits = [];
  for (const { kind, pairs } of groups) {
    const source = new CancellationTokenSource();
    const timer = setTimeout(() => source.cancel(), timeout);
    try {
      const result = await progress.during(kind, timeout, () => source.cancel(), () => raceCancellation(apart(() =>
        ext.ExtHostFileSystemEventService.$onWillRunFileOperation(kind, pairs, timeout, source.token)), source.token));
      // Late replies cannot add edits to an operation that has already continued.
      if (source.token.isCancellationRequested || !result?.edit?.edits?.length) continue;
      for (const name of result.extensionNames) names.add(name);
      edits.push(...result.edit.edits);
    } finally {
      clearTimeout(timer);
      source.dispose();
    }
  }
  if (edits.length) return { edits, names: [...names].join(', ') };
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

// A RelativePattern can point into an extension-provided filesystem. Keep
// these watches scoped by URI and session. The upstream dispatcher matches
// globs on fsPath alone, which cannot distinguish schemes or authorities.
export function providerWatchers({ ext, activate, handleFor, capabilities }) {
  const watches = new Map();
  function bind(entry, handle) {
    const { session, uri, options, log } = entry;
    const ignoreCase = !(capabilities.get(handle) & FileSystemProviderCapabilities.PathCaseSensitive);
    const resources = ignoreCase ? extUriIgnorePathCase : extUri;
    const excludes = parseWatcherPatterns(uri.fsPath, options.excludes ?? [], ignoreCase);
    const includes = parseWatcherPatterns(uri.fsPath, options.includes ?? [], ignoreCase);
    entry.handle = handle;
    entry.matches = child =>
      (options.recursive ? resources.isEqualOrParent(child, uri)
        : resources.isEqual(child, uri) || resources.isEqual(resources.dirname(child), uri))
      && !excludes.some(match => match(child.fsPath))
      && (!includes.length || includes.some(match => match(child.fsPath)));
    ext.ExtHostFileSystem.$watch(handle, session, uri, options).catch(log);
  }
  function release(entry) {
    if (entry.handle === undefined) return;
    ext.ExtHostFileSystem.$unwatch(entry.handle, entry.session).catch(entry.log);
    entry.handle = undefined;
  }
  return {
    watch(session, uri, options, log) {
      const entry = { session, uri, options, log };
      watches.set(session, entry);
      const handle = handleFor(uri.scheme);
      if (handle === undefined) activate('onFileSystem:' + uri.scheme).catch(log);
      else bind(entry, handle);
      return () => {
        watches.delete(session);
        release(entry);
      };
    },
    registered(handle, scheme) {
      for (const entry of watches.values()) {
        if (entry.handle === undefined && entry.uri.scheme === scheme) bind(entry, handle);
      }
    },
    unregistered(handle) {
      for (const entry of watches.values()) if (entry.handle === handle) release(entry);
    },
    changed(handle, events) {
      for (const entry of watches.values()) {
        if (entry.handle !== handle) continue;
        const batch = { session: entry.session, created: [], changed: [], deleted: [] };
        for (const { resource, type } of events) {
          const child = URI.revive(resource);
          if (!entry.matches(child)) continue;
          if (type === FileChangeType.ADDED) batch.created.push(child);
          if (type === FileChangeType.UPDATED) batch.changed.push(child);
          if (type === FileChangeType.DELETED) batch.deleted.push(child);
        }
        if (batch.created.length || batch.changed.length || batch.deleted.length) {
          ext.ExtHostFileSystemEventService.$onFileEvent(batch).catch(entry.log);
        }
      }
    },
  };
}

// String globs already subscribe to the workspace in ExtHostFileSystemEventService.
// Watch outside folders separately and let the upstream dispatcher filter globs.
export function createWatchers({ folders, ext, log, virtual, quiet, configuration }) {
  const roots = new Map(), watches = new Map();
  function start(folder, { recursive, session, owner, excludes = [], includes = [] }) {
    const excluded = matcher(folder, excludes), included = matcher(folder, includes);
    const started = Date.now();
    const pending = new Map();
    const created = new Set();
    let timer, closed = false;
    const isOwner = path => session !== undefined || (containingFolder(folders, path)?.uri.fsPath ?? owner) === owner;
    function flush() {
      timer = undefined;
      if (closed) return;
      const events = { session, created: [], changed: [], deleted: [] };
      for (const [path, kind] of pending) {
        if (!isOwner(path)) continue;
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
      // Listeners read these files, so documents without an editor come first.
      quiet.changed(events.changed.concat(events.created).map(uri => uri.fsPath))
        .then(() => ext.ExtHostFileSystemEventService.$onFileEvent(events)).catch(log);
    }
    const add = (kind, path) => {
      if (closed || !isOwner(path)) return;
      if (pending.get(path) !== 'rename') pending.set(path, kind);
      timer ??= setTimeout(() => {
        try { flush(); } catch (error) { log(error); }
      }, 40);
    };
    let single = false;
    const onEvent = (kind, name) => {
      if (!name) return;
      const path = single ? folder : join(folder, name);
      if (!single && (excluded(path) || (includes.length && !included(path)))) return;
      add(kind, path);
    };
    let stop;
    // Like Code - OSS, look every five seconds for a folder that is not there.
    function wait() {
      const looking = setInterval(() => {
        if (!existsSync(folder)) return;
        stop();
        add('rename', folder);
        begin();
      }, 5007).unref();
      stop = () => clearInterval(looking);
    }
    function fallback(error) {
      if (closed) return;
      if (!existsSync(folder)) {
        add('rename', folder);
        return wait();
      }
      log('Directory watch unavailable (' + error.code + ') for ' + folder + ', using bounded polling');
      stop = poll(folder, recursive, onEvent, log);
    }
    function begin() {
      try {
        single = statSync(folder).isFile();
        const watcher = watch(folder, { persistent: false, recursive }, onEvent);
        stop = () => watcher.close();
        watcher.once('error', fallback);
      } catch (error) {
        if (existsSync(folder)) fallback(error);
        else wait();
      }
    }
    begin();
    return () => { closed = true; clearTimeout(timer); stop(); };
  }
  function bindSession(session, entry) {
    if (!entry.path) return; // Extension providers manage non-file sessions.
    // Inside of the workspace, a session only adds what files.watcherExclude leaves out.
    const adds = !entry.recursive && entry.includes.length;
    if (containingFolder(folders, entry.path) && !adds) {
      entry.dispose?.();
      entry.dispose = undefined;
    } else {
      entry.dispose ??= start(entry.path, { ...entry, session });
    }
  }
  function startRoot(owner) {
    const { excludes, includes } = watchedPaths(configuration, owner);
    const key = JSON.stringify([excludes, includes]);
    const last = roots.get(owner);
    if (last?.key === key) return;
    last?.dispose();
    const stops = [owner, ...includes].map(path => start(path, { recursive: true, owner, excludes }));
    roots.set(owner, { key, dispose() { for (const stop of stops) stop(); } });
  }
  function rebind() {
    const paths = new Set(folders.map(folder => folder.uri.fsPath));
    for (const [path, root] of roots) {
      if (paths.has(path)) continue;
      root.dispose();
      roots.delete(path);
    }
    for (const path of paths) startRoot(path);
    for (const [session, entry] of watches) bindSession(session, entry);
  }
  rebind();
  const service = {
    $watch(_id, session, resource, options) {
      const uri = URI.revive(resource);
      watches.get(session)?.dispose?.();
      const { recursive, excludes, includes } = options;
      const entry = uri.scheme === 'file' ? { path: uri.fsPath, recursive: !!recursive, excludes: excludes ?? [], includes: includes ?? [] }
        : { dispose: virtual.watch(session, uri, options, log) };
      watches.set(session, entry);
      bindSession(session, entry);
    },
    $unwatch(session) {
      watches.get(session)?.dispose?.();
      watches.delete(session);
    },
  };
  return {
    service, rebind,
    shutdown() {
      for (const root of roots.values()) root.dispose();
      for (const entry of watches.values()) entry.dispose?.();
      roots.clear();
      watches.clear();
    },
  };
}
