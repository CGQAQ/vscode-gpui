// One repository of the API: its state, and calls that run Git. How Git is
// called and read comes from the library of VS Code. What a call does around
// that follows the class Repository in VS Code's extensions/git.
import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { basename, dirname, join, normalize, relative } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { CancellationTokenSource, EventEmitter, Uri, commands, window, workspace } from 'vscode';
import { GitError } from 'vs-git/git.ts';
import { GitErrorCodes, RefType, Status } from 'vs-git/api/git.constants.ts';
import { isDescendant, pathEquals } from 'vs-git/util.ts';
import bridge from './bridge.cjs';

const conflicts = {
  DD: Status.BOTH_DELETED, AU: Status.ADDED_BY_US, UD: Status.DELETED_BY_THEM, UA: Status.ADDED_BY_THEM,
  DU: Status.DELETED_BY_US, AA: Status.BOTH_ADDED, UU: Status.BOTH_MODIFIED,
};
const staged = {
  M: Status.INDEX_MODIFIED, A: Status.INDEX_ADDED, D: Status.INDEX_DELETED,
  R: Status.INDEX_RENAMED, C: Status.INDEX_COPIED, T: Status.TYPE_CHANGED,
};
const working = {
  M: Status.MODIFIED, D: Status.DELETED, A: Status.INTENT_TO_ADD, R: Status.INTENT_TO_RENAME, T: Status.TYPE_CHANGED,
};
// These are at their new name. The others are where they were.
const moved = [Status.MODIFIED, Status.DELETED, Status.INDEX_RENAMED, Status.INDEX_COPIED, Status.INTENT_TO_RENAME];
const isNew = change => change.status === Status.UNTRACKED || change.status === Status.IGNORED;

/** The groups of the Source Control view, from the lines of "git status". */
export function groups(root, lines, untracked) {
  const result = { mergeChanges: [], indexChanges: [], workingTreeChanges: [], untrackedChanges: [] };
  for (const { x, y, path, rename } of lines) {
    const originalUri = Uri.file(join(root, path));
    const renameUri = rename ? Uri.file(join(root, rename)) : undefined;
    const add = (group, status, renamed) => result[group].push(Object.freeze({
      uri: renamed && moved.includes(status) ? renamed : originalUri, originalUri, renameUri: renamed, status,
    }));
    const both = x + y;
    if (both === '??' || both === '!!') {
      const group = { mixed: 'workingTreeChanges', separate: 'untrackedChanges' }[untracked];
      if (group) add(group, both === '??' ? Status.UNTRACKED : Status.IGNORED);
    } else if (both in conflicts) {
      add('mergeChanges', conflicts[both]);
    } else {
      if (x in staged) add('indexChanges', staged[x], x === 'R' || x === 'C' ? renameUri : undefined);
      if (y in working) add('workingTreeChanges', working[y], renameUri);
    }
  }
  return result;
}

const nothing = { ...groups('', []), HEAD: undefined, remotes: [], submodules: [], worktrees: [], rebaseCommit: undefined };

export class Repository {
  #changed = new EventEmitter();
  #selected = new EventEmitter();
  #commit = new EventEmitter();
  #checkout = new EventEmitter();
  #values = nothing;
  #loading;
  #loaded;

  constructor(model, row, git) {
    this.model = model;
    this.git = git;
    this.row = row;
    this.closed = false;
    this.message = row.message ?? '';
    this.api = this.#createApi();
  }

  get root() { return this.row.root; }
  get values() { return this.#values; }

  setting(name, otherwise) {
    return workspace.getConfiguration('git', Uri.file(this.root)).get(name, otherwise);
  }

  /** Read all of it again. A newer call makes the result of an older one useless, so that waits for it. */
  load() {
    this.#loading?.cancel();
    this.#loading = new CancellationTokenSource();
    return this.#loaded = this.#read(this.#loading);
  }

  async #read(loading) {
    const { git } = this;
    try {
      const [HEAD, remotes, submodules, worktrees, rebaseCommit] = await Promise.all([
        git.getHEADRef(), git.getRemotes(), git.getSubmodules(), git.getWorktrees(), this.#rebaseCommit(),
      ]);
      this.virtual ??= await git.config('get', 'local', 'core.virtualfilesystem').then(value => value.length > 0, () => false);
      const untrackedChanges = this.setting('untrackedChanges', 'mixed');
      const { status } = await git.getStatus({
        limit: this.setting('statusLimit', 10000), ignoreSubmodules: this.setting('ignoreSubmodules', false),
        similarityThreshold: this.setting('similarityThreshold', 50), untrackedChanges, cancellationToken: loading.token,
      });
      if (loading !== this.#loading) return this.#loaded;
      if (this.closed) return;
      this.#values = { ...groups(this.root, status, untrackedChanges), HEAD, remotes, submodules, worktrees, rebaseCommit };
    } catch (error) {
      if (loading !== this.#loading) return this.#loaded;
      if (this.closed) return;
      throw error;
    }
    this.model.cache.update(this.#values.remotes, [], this.root);
    this.#changed.fire();
  }

  async #rebaseCommit() {
    const folder = this.git.dotGit.path;
    if (!['rebase-apply', 'rebase-merge'].some(name => existsSync(join(folder, name)))) return undefined;
    try {
      return await this.git.getCommit((await readFile(join(folder, 'REBASE_HEAD'), 'utf8')).trim());
    } catch {
      return undefined;
    }
  }

  /** What the window says about this repository. Whether that is news. */
  accept(row) {
    const selected = this.row.selected !== row.selected;
    this.row = row;
    if (selected) this.#selected.fire();
  }

  did(what) {
    if (what === 'commit') this.#commit.fire();
    if (what === 'checkout') this.#checkout.fire();
  }

  dispose() {
    this.closed = true;
    this.#loading?.cancel();
    for (const emitter of [this.#changed, this.#selected, this.#commit, this.#checkout]) emitter.dispose();
  }

  /** Run something, wait while another Git locks the repository, and look what has changed. */
  async run(work, { reads = false, patient = false, did } = {}) {
    if (this.closed) throw new Error('Repository not initialized');
    const again = [GitErrorCodes.RepositoryIsLocked,
      ...patient ? [GitErrorCodes.CantLockRef, GitErrorCodes.CantRebaseMultipleBranches] : []];
    const attempt = async () => {
      for (let count = 1; ; count++) {
        try {
          return await work(this.git);
        } catch (error) {
          if (count > 10 || !again.includes(error.gitErrorCode)) throw error;
          await pause(count * count * 50);
        }
      }
    };
    try {
      const result = await attempt();
      if (!reads) await this.load();
      return result;
    } catch (error) {
      if (!reads) await this.load().catch(() => {});
      throw error;
    } finally {
      this.did(did);
    }
  }

  read(work) { return this.run(work, { reads: true }); }

  async commit(message, { all, postCommitCommand, ...options } = {}) {
    const add = async git => { if (all) await git.add([], all === 'tracked' ? { update: true } : {}); };
    const clear = () => { if (message) bridge.host.setMessage(this.root); };
    if (this.values.rebaseCommit) {
      return this.run(async git => {
        await add(git);
        await git.rebaseContinue();
        clear();
      });
    }
    await this.run(async git => {
      await add(git);
      await git.commit(message, { ...options, requireUserConfig: options.requireUserConfig ?? this.setting('requireGitUserConfig') });
      clear();
    }, { did: 'commit' });
  }

  async #delete(paths) {
    if (!paths.length) return;
    if (!workspace.getConfiguration('git').get('discardUntrackedChangesToTrash', true)) return this.git.clean(paths);
    if (await bridge.host.trash(this.root, paths)) return;
    const left = paths.filter(path => existsSync(path));
    const place = process.platform === 'win32' ? 'Recycle Bin' : 'Trash';
    const text = `Failed to delete using the ${place}. Do you want to permanently delete instead?`;
    const button = left.length === 1 ? 'Delete File' : `Delete All ${left.length} Files`;
    if (await window.showWarningMessage(text, { modal: true }, button) === button) await this.git.clean(left);
  }

  #find(path, lists) {
    const name = Uri.file(path).toString();
    return lists.flatMap(list => this.values[list]).find(change => change.uri.toString() === name);
  }

  clean(paths) {
    return this.run(async git => {
      const modules = paths.filter(path => this.values.submodules.some(module => join(this.root, module.path) === path));
      const known = paths.filter(path => !modules.includes(path))
        .map(path => [path, this.#find(path, ['workingTreeChanges', 'untrackedChanges'])]).filter(([, change]) => change);
      await this.#delete(known.filter(([, change]) => isNew(change)).map(([path]) => path));
      const old = known.filter(([, change]) => !isNew(change)).map(([path]) => path);
      if (old.length) {
        await git.checkout('', old).catch(error => {
          if (error.gitErrorCode !== GitErrorCodes.BranchNotYetBorn) throw error;
        });
      }
      if (modules.length) await git.updateSubmodules(modules);
    });
  }

  restore(paths, options) {
    return this.run(async git => {
      const lists = ['indexChanges', 'workingTreeChanges', 'untrackedChanges'];
      const [added, others] = [[], []];
      for (const path of paths) {
        const change = this.#find(path, lists);
        (change && isNew(change) ? added : others).push(path);
      }
      await this.#delete(added);
      if (others.length) await git.restore(others, options);
    });
  }

  async show(ref, path) {
    return this.read(async git => {
      const bytes = await git.buffer(ref, path).catch(async error => {
        if (error.gitErrorCode !== GitErrorCodes.WrongCase) throw error;
        return git.buffer(ref, await git.getGitFilePath(ref, path));
      });
      return workspace.decode(bytes, { uri: Uri.file(path) });
    });
  }

  checkIgnore(paths) {
    const inside = paths.filter(path => isDescendant(this.root, path));
    if (!inside.length) return Promise.resolve(new Set());
    return this.read(async git => {
      try {
        const { stdout } = await git.exec(['check-ignore', '-v', '-z', '--stdin'], { input: inside.join('\0') });
        const parts = stdout.split('\0'), ignored = new Set();
        for (let at = 0; at + 3 < parts.length; at += 4) {
          // A pattern with "!" in front brings a file back.
          if (parts[at + 2] && !parts[at + 2].startsWith('!')) ignored.add(parts[at + 3]);
        }
        return ignored;
      } catch (error) {
        if (error.exitCode === 1) return new Set();
        if (/ is in submodule /.test(error.stderr)) error.gitErrorCode = GitErrorCodes.IsInSubmodule;
        throw error;
      }
    });
  }

  getRefs(query = {}, token) { return this.read(git => git.getRefs(query, token)); }

  async getBranches(query = {}, token) {
    const refs = await this.getRefs(query, token);
    return refs.filter(ref => ref.type === RefType.Head || ref.type === RefType.RemoteHead && query.remote);
  }

  getBranch(name) { return this.read(git => git.getBranch(name)); }

  /** Where a branch probably began, which VS Code remembers in the config. */
  async getBranchBase(name) {
    const branch = await this.getBranch(name);
    const key = `branch.${branch.name}.vscode-merge-base`;
    try {
      const known = await this.read(git => git.config('get', 'local', key));
      const base = known && await this.getBranch(known);
      if (base?.remote) return base;
    } catch { /* It is not there yet. */ }
    let base = await this.#beginning(name);
    if (base?.type === RefType.Head) {
      const { upstream } = base;
      base = upstream && await this.getBranch(`refs/remotes/${upstream.remote}/${upstream.name}`).catch(() => undefined);
    }
    if (!base) {
      const { remotes } = this.values;
      const remote = remotes.find(({ name }) => name === 'origin') ?? remotes[0];
      base = remote && await this.git.getDefaultBranch(remote.name).catch(() => undefined);
    }
    if (base) await this.run(git => git.config('add', 'local', key, `${base.remote}/${base.name}`));
    return base;
  }

  async #beginning(ref) {
    try {
      const created = await this.git.reflog(ref, 'branch: Created from *.');
      if (created.length !== 1) return undefined;
      const [, from] = created[0].match(/branch: Created from (.*)$/) ?? [];
      if (from && from !== 'HEAD') return await this.getBranch(from);
      const switches = await this.git.reflog('HEAD', `checkout: moving from .* to ${ref.replace('refs/heads/', '')}`);
      const [, before] = switches.at(-1)?.match(/checkout: moving from ([^\s]+)\s/) ?? [];
      return before && await this.getBranch(before);
    } catch {
      return undefined;
    }
  }

  fetch(options) {
    const prune = options.prune || this.setting('pruneOnFetch');
    return this.run(git => git.fetch({ ...options, prune }), { patient: true });
  }

  pull(unshallow) {
    return this.run(async git => {
      if (this.setting('fetchOnPull')) await git.fetch({ all: true, prune: this.setting('pruneOnFetch') });
      if (!await this.#wantsPull(git)) return;
      const options = { unshallow, tags: this.setting('pullTags'), autoStash: this.setting('autoStash') };
      try {
        await git.pull(false, undefined, undefined, options);
      } catch (error) {
        if (error.gitErrorCode !== GitErrorCodes.TagConflict || !await this.#replaceTags(git, error.stderr)) throw error;
        await git.pull(false, undefined, undefined, options);
      }
    }, { patient: true });
  }

  /** After a rebase somewhere else, a pull would bring each change twice. */
  async #wantsPull(git) {
    const settings = workspace.getConfiguration('git');
    if (settings.get('ignoreRebaseWarning')) return true;
    const branch = this.values.HEAD?.name;
    const range = `${branch ?? ''}...${branch ?? ''}@{upstream}`;
    const twice = await git.exec(['log', '--oneline', '--cherry', range, '--']).then(({ stdout }) => /^=/.test(stdout), () => false);
    if (!twice) return true;
    const text = `It looks like the current branch${branch ? ` "${branch}"` : ''} might have been rebased. Are you sure you still want to pull into it?`;
    const answer = await window.showWarningMessage(text, 'Always Pull', 'Pull', 'Don\'t Pull');
    if (answer === 'Always Pull') await settings.update('ignoreRebaseWarning', true, true);
    return answer === 'Always Pull' || answer === 'Pull';
  }

  async #replaceTags(git, text) {
    const remote = this.values.HEAD?.upstream?.remote;
    const tags = [...text.matchAll(/^ ! \[rejected\]\s+([^\s]+)\s+->\s+([^\s]+)\s+\(would clobber existing tag\)$/gm)].map(([, tag]) => tag);
    if (!remote || !tags.length) return false;
    if (!this.setting('replaceTagsWhenPull', false)) {
      const more = tags.length > 5 ? ` and ${tags.length - 5} more` : '';
      const question = `Unable to pull from remote repository due to conflicting tag(s): ${tags.slice(0, 5).join(', ')}${more}. Would you like to resolve the conflict by replacing the local tag(s)?`;
      const buttons = ['Replace Local Tag(s)', 'Always Replace Local Tag(s)'];
      const answer = await window.showErrorMessage(question, { modal: true }, ...buttons);
      if (!buttons.includes(answer)) return false;
      if (answer === buttons[1]) await workspace.getConfiguration('git').update('replaceTagsWhenPull', true, true);
    }
    await git.fetchTags({ remote, tags, force: true });
    return true;
  }

  push(remote, target, setUpstream = false, force) {
    return this.run(async git => {
      try {
        await git.push(remote, target, setUpstream, false, force);
      } catch (error) {
        if (!remote || !target || !await this.model.providers.handlePushError(this, remote, target, error)) throw error;
      }
    });
  }

  removeRemote(name) {
    const gone = this.values.remotes.filter(remote => remote.name === name);
    return this.run(async git => {
      await git.removeRemote(name);
      this.model.cache.update([], gone, this.root);
    });
  }

  createWorktree({ path, commitish = 'HEAD', branch, noTrack } = {}) {
    return this.run(async git => {
      if (path === undefined && branch !== undefined) {
        const prefix = this.setting('branchPrefix', '');
        const name = (branch.startsWith(prefix) ? branch.slice(prefix.length) : branch).replace(/\//g, '-');
        path = join(dirname(this.root), `${basename(this.root)}.worktrees`, name);
      }
      const known = path => this.values.worktrees.some(other => pathEquals(normalize(other.path), normalize(path)));
      let place = path;
      for (let count = 1; known(place); count++) place = `${path}-${count}`;
      await git.addWorktree({ path: place, commitish, branch, noTrack });
      bridge.host.worktreeCreated(this.root, place);
      return place;
    });
  }

  deleteWorktree(path, options) {
    return this.run(async git => {
      try {
        await git.deleteWorktree(path, options);
      } catch (error) {
        if (error.gitErrorCode !== GitErrorCodes.WorktreeContainsChanges) throw error;
        const what = options?.label ? `The worktree for session "${options.label}"` : 'The worktree';
        const text = `${what} contains modified or untracked files. Do you want to force delete?`;
        const answer = await window.showWarningMessage(text, { modal: true, detail: `Worktree: ${path}` }, 'Force Delete');
        if (answer === 'Force Delete') await git.deleteWorktree(path, { ...options, force: true });
      }
    });
  }

  stash(work) { return this.run(work); }

  /** Bring the changes of another worktree here. */
  async migrateChanges(path, { confirmation, deleteFromSource, untracked } = {}) {
    const source = this.model.around(Uri.file(path));
    if (!source) return void window.showWarningMessage('The source repository could not be found.');
    const lists = ['indexChanges', 'workingTreeChanges', 'untrackedChanges'];
    const names = (repository, lists) =>
      lists.flatMap(list => repository.values[list]).map(change => relative(repository.root, change.uri.fsPath));
    const theirs = names(source, lists), own = names(this, lists.slice(1));
    if (!theirs.length) return void await window.showInformationMessage('There are no changes in the selected worktree to migrate.');
    const both = theirs.filter(name => own.includes(name));
    if (both.length) {
      const more = both.length - 5;
      const list = both.slice(0, 5).join('\n ') + (more > 0 ? `\n and ${more} more file${more > 1 ? 's' : ''}...` : '');
      const text = `Your local changes to the following files would be overwritten by merge:\n ${list}\n\nPlease stage, commit, or stash your changes in the repository before migrating changes.`;
      return void await window.showErrorMessage(text, { modal: true });
    }
    if (confirmation) {
      const detail = 'This will apply the worktree\'s changes to this repository and discard changes in the worktree.\nThis is IRREVERSIBLE!';
      const text = 'Proceed with migrating changes to the current repository?';
      if (await window.showWarningMessage(text, { modal: true, detail }, 'Proceed') !== 'Proceed') return;
    }
    const at = ({ values: { HEAD } }) => HEAD?.name ?? HEAD?.commit;
    await source.stash(git => git.createStash(`migration:${at(source)}-${at(this)}`, untracked));
    const [{ index }] = await source.git.getStashes();
    const back = () => source.stash(git => git.popStash(index, { reinstateStagedChanges: true }));
    try {
      if (deleteFromSource) return await this.stash(git => git.popStash(index));
      await this.stash(git => git.applyStash(index));
    } catch (error) {
      await back();
      if (error.gitErrorCode !== GitErrorCodes.StashConflict) throw error;
      const text = 'There are merge conflicts from migrating changes. Please resolve them before committing.';
      window.showWarningMessage(text, 'Show Changes').then(answer => {
        if (answer) commands.executeCommand('workbench.view.scm');
      });
      return;
    }
    await back();
  }

  #createApi() {
    const own = this, read = work => this.read(work), run = (work, options) => this.run(work, options);
    const similarityThreshold = () => this.setting('similarityThreshold', 50);
    const state = Object.freeze({
      get HEAD() { return own.values.HEAD; },
      get refs() { return []; },
      get remotes() { return [...own.values.remotes]; },
      get submodules() { return [...own.values.submodules]; },
      get worktrees() { return own.values.worktrees; },
      get rebaseCommit() { return own.values.rebaseCommit; },
      get mergeChanges() { return [...own.values.mergeChanges]; },
      get indexChanges() { return [...own.values.indexChanges]; },
      get workingTreeChanges() { return [...own.values.workingTreeChanges]; },
      get untrackedChanges() { return [...own.values.untrackedChanges]; },
      onDidChange: this.#changed.event,
    });
    return Object.freeze({
      rootUri: Uri.file(this.root), kind: this.git.kind, state,
      get isUsingVirtualFileSystem() { return own.virtual === true; },
      ui: Object.freeze({ get selected() { return own.row.selected === true; }, onDidChange: this.#selected.event }),
      inputBox: Object.freeze({
        get value() { return own.message; },
        set value(text) { bridge.host.setMessage(own.root, own.message = String(text)); },
      }),
      onDidCommit: this.#commit.event, onDidCheckout: this.#checkout.event,

      getConfigs: () => read(git => git.getConfigs('local')),
      getConfig: key => read(git => git.config('get', 'local', key)),
      setConfig: (key, value) => run(git => git.config('add', 'local', key, value)),
      unsetConfig: key => run(git => git.config('unset', 'local', key)),
      getGlobalConfig: key => read(git => git.config('get', 'global', key)),

      getObjectDetails: (ref, path) => read(git => git.getObjectDetails(ref, path)),
      detectObjectType: object => read(git => git.detectObjectType(object)),
      buffer: (ref, path) => read(git => git.buffer(ref, path)),
      show: (ref, path) => this.show(ref, path),
      getCommit: ref => this.git.getCommit(ref),

      add: paths => run(git => git.add(paths)),
      revert: paths => run(git => git.revert('HEAD', paths)),
      clean: paths => this.clean(paths),
      restore: (paths, options) => this.restore(paths, options),
      apply: (patch, options) => run(git => git.apply(patch, typeof options === 'boolean' ? { reverse: options } : options)),

      diff: cached => read(git => git.diff(cached)),
      diffWithHEAD: path => read(git => git.diffWithHEAD(path)),
      diffWithHEADShortStats: path => read(git => git.diffWithHEADShortStats(path)),
      diffWith: (ref, path) => read(git => git.diffWith(ref, path)),
      diffIndexWithHEAD: path => read(git => git.diffIndexWithHEAD(path)),
      diffIndexWithHEADShortStats: path => read(git => git.diffIndexWithHEADShortStats(path)),
      diffIndexWith: (ref, path) => read(git => git.diffIndexWith(ref, path)),
      diffBlobs: (one, two) => read(git => git.diffBlobs(one, two)),
      diffBetween: (one, two, path) => read(git => git.diffBetween(one, two, path)),
      diffBetweenPatch: (one, two, path) => read(git => git.diffBetweenPatch(`${one}...${two}`, { path })),
      diffBetweenWithStats: (one, two, path) =>
        read(git => git.diffBetweenWithStats(`${one}...${two}`, { path, similarityThreshold: similarityThreshold() })),
      diffBetweenWithStats2: (ref, path) =>
        read(git => git.diffBetweenWithStats(ref, { path, similarityThreshold: similarityThreshold() })),
      hashObject: data => run(git => git.hashObject(data)),

      createBranch: (name, checkout, ref) => run(git => git.branch(name, checkout, ref)),
      deleteBranch: (name, force) => run(async git => {
        await git.deleteBranch(name, force);
        await git.config('unset', 'local', `branch.${name}.vscode-merge-base`);
      }),
      getBranch: name => this.getBranch(name),
      getBranches: (query, token) => this.getBranches(query, token),
      getBranchBase: name => this.getBranchBase(name),
      setBranchUpstream: (name, upstream) => run(git => git.setBranchUpstream(name, upstream)),
      checkIgnore: paths => this.checkIgnore(paths),
      getRefs: (query, token) => this.getRefs(query, token),
      getRemoteRefs: (remote, options) => read(git => git.getRemoteRefs(remote, options)),
      getMergeBase: (one, two) => read(git => git.getMergeBase(one, two)),
      tag: (name, message, ref) => run(git => git.tag({ name, message, ref })),
      deleteTag: name => run(git => git.deleteTag(name)),

      status: () => run(async () => {}),
      checkout: ref => run(git => git.checkout(ref, [], {}), { did: 'checkout' }),
      addRemote: (name, url) => run(git => git.addRemote(name, url)),
      removeRemote: name => this.removeRemote(name),
      renameRemote: (name, other) => run(git => git.renameRemote(name, other)),
      fetch: (first, ref, depth, prune) =>
        this.fetch(first !== undefined && typeof first !== 'string' ? first : { remote: first, ref, depth, prune }),
      pull: unshallow => this.pull(unshallow),
      push: (remote, branch, setUpstream, force) => this.push(remote, branch, setUpstream, force),
      pushRefWithLease: (remote, branch, next, expected) => run(git => git.pushRefWithLease(remote, branch, next, expected)),

      blame: path => read(git => git.blame(path)),
      log: options => read(git => git.log(options)),
      commit: (message, options) => this.commit(message, options),
      merge: ref => run(git => git.merge(ref, { signCommit: this.setting('enableCommitSigning') === true })),
      mergeAbort: () => run(git => git.mergeAbort()),
      rebase: (branch, options) => run(git => git.rebase(branch, options)),
      rebaseAbort: () => run(git => git.rebaseAbort()),
      rebaseContinue: () => run(git => git.rebaseContinue()),
      updateRef: (ref, next, old) => run(git => git.updateRef(ref, next, old)),
      resetKeep: ref => run(git => git.resetKeep(ref)),

      createStash: options => run(git => git.createStash(options?.message, options?.includeUntracked, options?.staged)),
      applyStash: index => run(git => git.applyStash(index)),
      popStash: index => run(git => git.popStash(index)),
      dropStash: index => run(git => git.dropStash(index)),
      createWorktree: options => this.createWorktree(options),
      deleteWorktree: (path, options) => this.deleteWorktree(path, options),
      migrateChanges: (path, options) => this.migrateChanges(path, options),
      generateRandomBranchName: () => bridge.host.branchName(this.root),
      isBranchProtected: branch => this.model.providers.isProtected(this, branch ?? this.values.HEAD),
    });
  }
}

export { GitError };
