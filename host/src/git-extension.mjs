import { createRequire } from 'node:module';
import { lstat } from 'node:fs/promises';
import { isAbsolute, join, relative, sep } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { picture } from './pictures.mjs';
import { statusLabel } from './item-icons.mjs';

const holds = (folder, path) => {
  const part = relative(folder, path);
  return part !== '..' && !part.startsWith('..' + sep) && !isAbsolute(part);
};

// The pinned ExtHostGitExtension owns its repository handles and listeners.
// Never trust the URI of an installed provider as a workbench path or follow
// it to a parent repo. Our own extension only knows what the window tells it.
export function createGitExtension({ workspace, extensions, ext, trust, request, send, log }) {
  const provider = extensions.find(e => e.identifier.value.toLowerCase() === 'vscode.git');
  const api = ext.ExtHostGitExtension;
  // Resolve from the extension's own location. Node caches CommonJS modules by
  // exact path, and URI.fsPath spells a Windows drive differently from this file.
  const bridge = provider?.isBuiltin
    ? createRequire(join(provider.extensionLocation.fsPath, 'extension.cjs'))('./bridge.cjs') : undefined;
  const handles = new Map(), runs = new Map();
  let generation = 0, pending, again, timer, closed = false, awake = false, offered, count = 0;
  const allowed = () => trust.current();
  const live = version => !closed && version === generation;
  const ask = call => request({ type: 'git', call });

  async function trusted(version) {
    const ok = await allowed();
    if (!live(version)) return false;
    if (!ok) {
      handles.clear();
      bridge?.extension?.retain(() => false);
    }
    return ok;
  }

  async function discover(version) {
    if (!await trusted(version)) return;
    const folders = new Map(workspace.folders.map(({ uri }) => [uri.fsPath, uri]));
    if (bridge) {
      const reply = await request({ type: 'gitRepositories' });
      if (!await trusted(version)) return;
      // The window finds repositories in the folders, and those around them that somebody has opened.
      const rows = reply.ok && Array.isArray(reply.value) ? reply.value.filter(row => typeof row?.root === 'string') : [];
      await bridge.extension?.publish(rows);
      folders.clear();
      for (const { root } of rows) if (bridge.extension?.get(root)) folders.set(root, URI.file(root));
    } else {
      for (const path of folders.keys()) {
        const meta = await lstat(join(path, '.git')).catch(() => undefined);
        if (!meta?.isDirectory() && !meta?.isFile()) folders.delete(path);
      }
    }
    if (!await trusted(version)) return;
    const known = new Set();
    for (const [handle, record] of handles) {
      if (folders.has(record.path)) known.add(record.path);
      else handles.delete(handle);
    }
    // Open serially, as in MainThreadGitExtensionService. The extension host
    // replaces a listener when a repository is re-created at an existing URI.
    for (const [path, uri] of folders) {
      if (!live(version)) return;
      if (bridge && known.has(path)) continue;
      const opened = await api.$openRepository(uri);
      if (!live(version)) return;
      const root = URI.revive(opened?.rootUri);
      if (root?.scheme === 'file' && !root.authority && root.fsPath === uri.fsPath) {
        handles.set(opened.handle, { path, version });
      }
    }
  }

  function refresh() {
    if (!provider || closed || process.env.CODE_GPUI_BUILTIN_GIT === '0') return;
    // Nobody looks at the API yet.
    if (bridge && (!awake || !bridge.extension)) return;
    if (pending) {
      again = true;
      return pending;
    }
    pending = (async () => {
      do {
        again = false;
        await discover(generation);
      } while (again && !closed);
    })().catch(error => log(`Unable to refresh Git extension state. ${error?.message ?? ''}`))
      .finally(() => { pending = undefined; });
    return pending;
  }

  function wake() {
    if (awake || closed) return;
    awake = true;
    // Files change without Git, and nobody says so.
    timer = setInterval(() => { if (!pending) refresh(); }, 4000).unref();
    queueMicrotask(refresh);
  }

  // What our own extension can do. It never sees the pipe to the window.
  if (bridge) {
    bridge.host = {
      wake, log,
      refresh() { wake(); return refresh(); },
      run({ cwd, args, env, input }, output) {
        const id = ++count;
        runs.set(id, output);
        const done = allowed()
          .then(ok => ok ? ask({ op: 'run', id, cwd, args, env, input, progress: args[0] === 'clone' }) : { ok: false })
          .then(reply => reply.ok ? reply.value : undefined).finally(() => runs.delete(id));
        return { done, stop() { send({ type: 'git', call: { op: 'stop', id } }); } };
      },
      async program() {
        const reply = await ask({ op: 'program' });
        if (!reply.ok) throw new Error('Git not found.');
        return reply.value;
      },
      async branchName(root) { return (await ask({ op: 'branchName', root })).value ?? undefined; },
      async trash(root, paths) { return (await ask({ op: 'trash', root, paths })).ok; },
      setMessage(root, text) { send({ type: 'git', call: { op: 'message', root, text } }); },
      offer(offer) {
        const text = JSON.stringify(offer);
        // Most windows have no extension with something to add.
        const nothing = !offer.sources && !offer.credentials && !offer.pushErrors && !offer.details
          && !offer.publishers.length && offer.repositories.every(({ protection, after }) => !protection.length && !after.length);
        if (text === offered || nothing && !offered) return;
        offered = nothing ? undefined : text;
        send({ type: 'git', call: { op: 'offer', ...offer } });
      },
    };
  }

  // Questions of the window for what other extensions have registered.
  const answers = {
    credentials: ({ providers }, { address }) => providers.credentials(address),
    pickSource: ({ providers }) => providers.pickSource(),
    publish: ({ providers }, { publisher }, repository) => providers.publish(repository, publisher),
    afterCommit: ({ providers }, { command }, repository) => providers.runAfterCommit(repository, command),
    pushFailed: ({ providers }, error, repository) => providers.pushFailed(repository, error),
    avatars: ({ providers }, question, repository) => providers.avatars(repository, question),
    async commitDetails({ providers }, question, repository) {
      const { commands, ...rest } = await providers.commitDetails(repository, question);
      return { ...rest, commands: commands.map(({ title, ...command }) => ({ ...command, ...statusLabel(title, title) })) };
    },
    picture: (_, { address }) => picture(address),
  };

  return {
    async start() {
      if (!provider || process.env.CODE_GPUI_BUILTIN_GIT === '0' || !await api.$isGitExtensionAvailable() || closed) return;
      if (!bridge) return refresh();
      // Without other extensions nobody needs the API, and Git has less to do.
      if (extensions.some(e => !e.isBuiltin)) wake();
    },
    /** Something has changed in the window. `did` says what somebody did there. */
    async updated({ root, did, published } = {}) {
      await refresh();
      const model = bridge?.extension, repository = model?.get(root);
      if (!repository) return;
      if (did) repository.did(did);
      if (published) model.providers.published(repository, published);
    },
    /** After a command, so that an extension sees what it has changed. */
    async follow() { if (bridge && awake) await refresh(); },
    output({ id, text }) { runs.get(id)?.(text); },
    message({ root, text }) { bridge?.extension?.message(root, text); },
    async ask({ id, what, root, ...rest }) {
      const model = bridge?.extension;
      let value;
      try {
        const repository = model?.get(root);
        if (model && (root === undefined || repository)) value = await answers[what](model, rest, repository);
      } catch (error) {
        log(`[git] ${what}: ${error?.message ?? error}`);
      }
      send({ type: 'git', call: { op: 'answer', id, value: value ?? null } });
    },
    rebind() {
      generation++;
      const roots = workspace.folders.map(({ uri }) => uri.fsPath);
      const stays = path => roots.some(root => holds(root, path) || holds(path, root));
      for (const [handle, record] of handles) {
        if (!stays(record.path)) handles.delete(handle);
        else handles.set(handle, { path: record.path, version: generation });
      }
      bridge?.extension?.retain(stays);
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
      bridge?.extension?.retain(() => false);
    },
  };
}
