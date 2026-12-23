// Read-only subset of extensions/git/src/api/git.d.ts. Native status is the
// sole data source. No extension-provided path or Git arguments cross the pipe.
const { isAbsolute, relative, resolve, sep } = require('node:path');
const { isDeepStrictEqual } = require('node:util');

const conflicts = new Map([['AU', 12], ['UA', 13], ['DU', 14], ['UD', 15], ['AA', 16], ['DD', 17], ['UU', 18]]);
const index = new Map([['M', 0], ['A', 1], ['D', 2], ['T', 11]]);
const working = new Map([['M', 5], ['D', 6], ['U', 7], ['A', 9], ['T', 11]]);
const empty = Object.freeze([]);
// Git reports forward slashes on every system. A backslash separates only on Windows.
const separator = sep === '/' ? '/' : /[\\/]/;
let snapshot, apply, refresh;

exports.bind = callback => { refresh = callback; };
exports.publish = rows => { snapshot = rows; apply?.(rows); };
exports.retain = roots => { if (snapshot) exports.publish(snapshot.filter(row => roots.has(row.root))); };

function inside(root, path) {
  const part = relative(root, path);
  return part !== '..' && !part.startsWith('..' + sep) && !isAbsolute(part);
}

function state(row, Uri) {
  const upstream = row.upstream ? Object.freeze({ remote: row.upstream.remote, name: row.upstream.name }) : undefined;
  const HEAD = Object.freeze({
    type: 0, name: row.branch || undefined, commit: row.head || undefined, upstream,
    ahead: upstream && row.ahead, behind: upstream && row.behind,
  });
  const remotes = (row.remotes ?? []).map(({ name, fetchUrl, pushUrl }) =>
    Object.freeze({ name, fetchUrl, pushUrl, isReadOnly: pushUrl === 'no_push' }));
  const result = { remotes, HEAD, mergeChanges: [], indexChanges: [], workingTreeChanges: [], untrackedChanges: [] };
  for (const change of row.changes) {
    const { path, staged, status } = change;
    if (!path || isAbsolute(path) || path.split(separator).some(part => !part || ['.', '..', '.git'].includes(part.toLowerCase()))) continue;
    const full = resolve(row.root, path);
    if (!inside(row.root, full)) continue;
    const uri = Uri.file(full);
    const merge = conflicts.has(status);
    const code = (merge ? conflicts : staged ? index : working).get(status);
    if (code === undefined) continue;
    const list = merge ? result.mergeChanges : staged ? result.indexChanges :
      code === 7 ? result.untrackedChanges : result.workingTreeChanges;
    list.push(Object.freeze({ uri, originalUri: uri, renameUri: undefined, status: code }));
  }
  for (const value of Object.values(result)) Object.freeze(value);
  return result;
}

exports.activate = ({ Uri, EventEmitter }, context) => {
  const opened = new EventEmitter(), closed = new EventEmitter(), initialized = new EventEmitter();
  const enablement = new EventEmitter();
  const entries = new Map();
  let ready = false;

  function add(row) {
    const changed = new EventEmitter();
    const entry = { row, changed, value: state(row, Uri) };
    const current = Object.freeze({
      get HEAD() { return entry.value.HEAD; },
      get mergeChanges() { return entry.value.mergeChanges; },
      get indexChanges() { return entry.value.indexChanges; },
      get workingTreeChanges() { return entry.value.workingTreeChanges; },
      get untrackedChanges() { return entry.value.untrackedChanges; },
      get remotes() { return entry.value.remotes; },
      refs: empty, submodules: empty, worktrees: empty, onDidChange: changed.event,
    });
    entry.repository = Object.freeze({
      rootUri: Uri.file(row.root), state: current,
      async status() {
        if (entries.get(row.root) !== entry) throw new Error('Repository is closed');
        await refresh();
      },
    });
    entries.set(row.root, entry);
    opened.fire(entry.repository);
  }

  apply = rows => {
    const roots = new Set(rows.map(r => r.root));
    for (const [root, entry] of entries) {
      if (roots.has(root)) continue;
      entries.delete(root);
      entry.changed.dispose();
      closed.fire(entry.repository);
    }
    for (const row of rows) {
      const existing = entries.get(row.root);
      if (!existing) add(row);
      else if (!isDeepStrictEqual(row, existing.row)) {
        existing.row = row;
        existing.value = state(row, Uri);
        existing.changed.fire();
      }
    }
    if (!ready) {
      ready = true;
      initialized.fire('initialized');
    }
  };
  if (snapshot) apply(snapshot);
  context.subscriptions.push({ dispose() {
    apply?.([]);
    apply = undefined;
    for (const emitter of [opened, closed, initialized, enablement]) emitter.dispose();
  } });

  function getRepository(uri) {
    if (uri?.scheme !== 'file' || uri.authority || !isAbsolute(uri.fsPath)) return null;
    let result;
    for (const [root, entry] of entries) {
      if (inside(root, uri.fsPath) && (!result || root.length > result.rootUri.fsPath.length)) result = entry.repository;
    }
    return result ?? null;
  }

  const api = Object.freeze({
    codeGPUIReadOnly: true,
    get state() { return ready ? 'initialized' : 'uninitialized'; },
    get repositories() { return [...entries.values()].map(e => e.repository); },
    onDidOpenRepository: opened.event, onDidCloseRepository: closed.event, onDidChangeState: initialized.event,
    getRepository,
    async getRepositoryRoot(uri) { return getRepository(uri)?.rootUri ?? null; },
    async openRepository(uri) {
      if (!ready) await refresh();
      return getRepository(uri);
    },
  });
  return Object.freeze({
    enabled: true, onDidChangeEnablement: enablement.event,
    getAPI(version) {
      if (version !== 1) throw new Error('Code GPUI supports only read-only Git API v1');
      return api;
    },
  });
};
