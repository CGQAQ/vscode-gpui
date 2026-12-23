import { createRequire } from 'node:module';
import { lstat } from 'node:fs/promises';
import { join } from 'node:path';
import { URI } from 'vs/base/common/uri.js';

// The pinned ExtHostGitExtension owns its repository handles and listeners.
// Never trust a provider URI as a workbench path or follow it to a parent repo.
export function createGitExtension({ workspace, extensions, ext, trust, request, send, log }) {
  const provider = extensions.find(e => e.identifier.value.toLowerCase() === 'vscode.git');
  const api = ext.ExtHostGitExtension;
  // Resolve from the extension's own location. Node caches CommonJS modules by
  // exact path, and URI.fsPath spells a Windows drive differently from this file.
  const local = provider?.isBuiltin
    ? createRequire(join(provider.extensionLocation.fsPath, 'extension.cjs'))('./provider.cjs') : undefined;
  const handles = new Map();
  let generation = 0, pending, again, timer, closed = false;
  const allowed = () => trust.service.$requestWorkspaceTrust();
  const live = version => !closed && version === generation;

  async function trusted(version) {
    const ok = await allowed();
    if (!live(version)) return false;
    if (!ok) {
      handles.clear();
      local?.publish([]);
    }
    return ok;
  }

  async function discover(version) {
    if (!await trusted(version)) return;
    const folders = new Map(workspace.folders.map(({ uri }) => [uri.fsPath, uri]));
    if (local) {
      const reply = await request({ type: 'gitRepositories' });
      if (!await trusted(version)) return;
      const rows = reply.ok && Array.isArray(reply.value)
        ? reply.value.filter(row => folders.has(row.root) && Array.isArray(row.changes)) : [];
      local.publish(rows);
      const included = new Set(rows.map(r => r.root));
      for (const path of folders.keys()) if (!included.has(path)) folders.delete(path);
    } else {
      for (const path of folders.keys()) {
        const meta = await lstat(join(path, '.git')).catch(() => undefined);
        if (!meta?.isDirectory() && !meta?.isFile()) folders.delete(path);
      }
    }
    if (!local && !await trusted(version)) return;
    const known = new Set();
    for (const [handle, record] of handles) {
      if (folders.has(record.path)) known.add(record.path);
      else handles.delete(handle);
    }
    // Open serially, as in MainThreadGitExtensionService. The extension host
    // replaces a listener when a repository is re-created at an existing URI.
    for (const [path, uri] of folders) {
      if (!live(version)) return;
      if (local && known.has(path)) continue;
      const opened = await api.$openRepository(uri);
      if (!live(version)) return;
      const root = URI.revive(opened?.rootUri);
      if (root?.scheme === 'file' && !root.authority && root.fsPath === path) {
        handles.set(opened.handle, { path, version });
      }
    }
  }

  function refresh() {
    if (!provider || closed || process.env.CODE_GPUI_BUILTIN_GIT === '0') return;
    if (pending) {
      again = true;
      return pending;
    }
    pending = (async () => {
      do {
        again = false;
        await discover(generation);
      } while (again && !closed);
    })().catch(() => log('Unable to refresh Git extension state.')).finally(() => { pending = undefined; });
    return pending;
  }
  local?.bind(() => pending ?? refresh());

  return {
    async start() {
      if (!provider || process.env.CODE_GPUI_BUILTIN_GIT === '0' || !await api.$isGitExtensionAvailable() || closed) return;
      // Avoid periodic Git processes for language-only hosts or overlapping
      // scans when a large workspace takes longer than the polling interval.
      if (local && extensions.some(e => !e.isBuiltin)) {
        timer = setInterval(() => { if (!pending) refresh(); }, 4000).unref();
      }
      await refresh();
    },
    refresh,
    rebind() {
      generation++;
      const roots = new Set(workspace.folders.map(({ uri }) => uri.fsPath));
      for (const [handle, record] of handles) {
        if (!roots.has(record.path)) handles.delete(handle);
        else handles.set(handle, { path: record.path, version: generation });
      }
      local?.retain(roots);
      refresh();
    },
    service: {
      async $onDidChangeRepository(handle) {
        const record = handles.get(handle);
        if (!record || !live(record.version)) return;
        const state = await api.$getRepositoryState(handle);
        if (!state || !await trusted(record.version) || handles.get(handle) !== record) return;
        // Only the selected native Git pane needs invalidating. The native
        // workbench re-reads porcelain itself before offering any mutations.
        send({ type: 'gitRepositoryChanged', root: record.path });
      },
    },
    shutdown() {
      closed = true;
      clearInterval(timer);
      handles.clear();
      local?.publish([]);
    },
  };
}
