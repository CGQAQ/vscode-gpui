// The Git extension that other extensions see. The window shows repositories
// and runs Git. This keeps their state for the API, version 1 in
// extensions/git/src/api/git.d.ts of VS Code.
import { realpath } from 'node:fs/promises';
import { arch, platform, release, type, version as systemVersion } from 'node:os';
import { Disposable, EventEmitter, Uri, commands, env, extensions, version, workspace } from 'vscode';
import { Git } from 'vs-git/git.ts';
import { CloneManager } from 'vs-git/cloneManager.ts';
import { RepositoryCache } from 'vs-git/repositoryCache.ts';
import { GitErrorCodes, RefType, Status } from 'vs-git/api/git.constants.ts';
import { isDescendant } from 'vs-git/util.ts';
import { fromGitUri, isGitUri, toGitUri } from 'vs-git/uri.ts';
import bridge from './bridge.cjs';
import { Contents } from './contents.mjs';
import { Providers } from './providers.mjs';
import { Repository } from './repository.mjs';

const same = (one, other) => JSON.stringify({ ...one, selected: 0, message: 0 }) === JSON.stringify({ ...other, selected: 0, message: 0 });

class Model {
  #opened = new EventEmitter();
  #closed = new EventEmitter();
  #state = new EventEmitter();
  #order = [];
  #open = new Map();
  onDidOpenRepository = this.#opened.event;
  onDidCloseRepository = this.#closed.event;
  onDidChangeState = this.#state.event;
  ready = false;

  constructor(context) {
    // The library also warns about each setting that is not there.
    const quiet = () => {};
    this.logger = { trace: quiet, debug: quiet, info: quiet, warn: quiet, error: text => bridge.host?.log(`[git] ${text}`) };
    this.cache = new RepositoryCache(context.globalState, this.logger);
    this.providers = new Providers(this);
  }

  /** The library of VS Code, once the window has said which Git there is. */
  start() {
    return this.#library ??= bridge.host.program().then(({ path, version: found }) => {
      const system = `${systemVersion() ?? type()} ${release()}; ${platform()} ${arch()}`;
      const userAgent = `git/${found} (${system}) vscode/${version} (${env.appName})`;
      this.git = new Git({ gitPath: path, version: found, userAgent });
      this.clones = new CloneManager({ git: this.git }, { sendTelemetryEvent() {} }, this.cache);
      return this.git;
    }).catch(error => {
      this.#library = undefined;
      throw error;
    });
  }
  #library;

  all() { return this.#order.map(root => this.#open.get(root)).filter(Boolean); }
  get(root) { return this.#open.get(root); }

  around(uri) {
    if (uri?.scheme !== 'file' && !(uri && isGitUri(uri))) return undefined;
    const path = isGitUri(uri) ? fromGitUri(uri).path : uri.fsPath;
    const inside = this.all().filter(repository => isDescendant(repository.root, path)
      || repository.git.rootRealPath && isDescendant(repository.git.rootRealPath, path));
    return inside.reduce((best, one) => !best || one.root.length > best.root.length ? one : best, undefined);
  }

  /** Follow the list of the window. */
  async publish(rows) {
    this.retain(row => rows.some(({ root }) => root === row));
    this.#order = rows.map(({ root }) => root);
    if (rows.length) await this.start();
    await Promise.all(rows.map(async row => {
      try {
        const known = this.#open.get(row.root);
        if (!known) return await this.#add(row);
        const news = !same(known.row, row);
        known.accept(row);
        if (news) await known.load();
      } catch (error) {
        this.logger.error(`${row.root}: ${error.stderr || error.message}`);
      }
    }));
    if (!this.ready) {
      this.ready = true;
      this.#state.fire('initialized');
    }
    this.providers.tell();
  }

  async #add(row) {
    const { git } = this;
    const [folder, real] = await Promise.all([git.getRepositoryDotGit(row.root), realpath(row.root)]);
    const library = git.open(row.root, real === row.root ? undefined : real, folder, this.logger);
    const repository = new Repository(this, row, library);
    await repository.load();
    // The window can have closed it by now.
    if (!this.#order.includes(row.root)) return repository.dispose();
    this.#open.set(row.root, repository);
    this.#opened.fire(repository.api);
  }

  retain(stays) {
    this.#order = this.#order.filter(stays);
    for (const [root, repository] of this.#open) {
      if (stays(root)) continue;
      this.#open.delete(root);
      repository.dispose();
      this.#closed.fire(repository.api);
    }
  }

  /** The window has a new text in the field for the message. */
  message(root, text) {
    const repository = this.#open.get(root);
    if (repository) repository.message = text;
  }

  dispose() {
    this.retain(() => false);
    for (const emitter of [this.#opened, this.#closed, this.#state, this.providers]) emitter.dispose();
    bridge.extension = undefined;
  }
}

const nameOf = (names, value) => Object.keys(names).find(name => names[name] === value) ?? 'UNKNOWN';

function createApi(model) {
  const { providers } = model;
  const repositoryOf = uri => model.around(uri)?.api ?? null;
  const open = async path => {
    await commands.executeCommand('git.openRepository', path);
    await bridge.host.refresh();
  };
  return Object.freeze({
    git: Object.freeze({ get path() { return model.git?.path ?? ''; } }),
    get state() { return model.ready ? 'initialized' : 'uninitialized'; },
    get repositories() { return model.all().map(repository => repository.api); },
    get recentRepositories() { return model.cache.recentRepositories; },
    onDidChangeState: model.onDidChangeState, onDidPublish: providers.onDidPublish,
    onDidOpenRepository: model.onDidOpenRepository, onDidCloseRepository: model.onDidCloseRepository,
    toGitUri: (uri, ref) => toGitUri(uri, ref),
    getRepository: repositoryOf,
    async getRepositoryRoot(uri) {
      const known = repositoryOf(uri);
      if (known) return known.rootUri;
      try {
        return Uri.file(await (await model.start()).getRepositoryRoot(uri.fsPath));
      } catch (error) {
        if ([GitErrorCodes.NotAGitRepository, GitErrorCodes.NotASafeGitRepository].includes(error.gitErrorCode)) return null;
        throw error;
      }
    },
    async getRepositoryWorkspace(uri) {
      return model.cache.get(uri.toString())?.map(({ workspacePath }) => Uri.file(workspacePath)) ?? null;
    },
    async init(root, options) {
      await (await model.start()).init(root.fsPath, options);
      await open(root.fsPath);
      return repositoryOf(root);
    },
    async clone(uri, { parentPath, ...options } = {}) {
      await model.start();
      const path = await model.clones.clone(uri.toString(), { ...options, parentPath: parentPath?.fsPath });
      return path ? Uri.file(path) : null;
    },
    async openRepository(root) {
      if (root?.scheme !== 'file') return null;
      if (!model.ready) await bridge.host.refresh();
      if (!repositoryOf(root)) await open(root.fsPath);
      return repositoryOf(root);
    },
    registerRemoteSourcePublisher: publisher => providers.registerRemoteSourcePublisher(publisher),
    registerRemoteSourceProvider: provider => providers.registerRemoteSourceProvider(provider),
    registerCredentialsProvider: provider => providers.registerCredentialsProvider(provider),
    registerPostCommitCommandsProvider: provider => providers.registerPostCommitCommandsProvider(provider),
    registerPushErrorHandler: handler => providers.registerPushErrorHandler(handler),
    registerBranchProtectionProvider: (root, provider) => providers.registerBranchProtectionProvider(root, provider),
    registerSourceControlHistoryItemDetailsProvider: provider => providers.registerSourceControlHistoryItemDetailsProvider(provider),
  });
}

function registerCommands(model, api) {
  // Nobody has asked for the API before the first of these.
  const register = (name, run) => commands.registerCommand(`git.api.${name}`, async argument => {
    if (!model.ready) await bridge.host.refresh();
    return run(argument);
  });
  const refOf = ref => ref && { ...ref, type: nameOf(RefType, ref.type) };
  const changeOf = ({ uri, originalUri, renameUri, status }) => ({
    uri: uri.toString(), originalUri: originalUri.toString(), renameUri: renameUri?.toString(), status: nameOf(Status, status),
  });
  return Disposable.from(
    register('getRepositories', () => api.repositories.map(({ rootUri }) => rootUri.toString())),
    register('getRepositoryState', uri => {
      const state = api.getRepository(Uri.parse(uri))?.state;
      if (!state) return null;
      const { remotes, submodules, worktrees, rebaseCommit } = state;
      return {
        HEAD: refOf(state.HEAD), refs: state.refs.map(refOf), remotes, submodules, worktrees, rebaseCommit,
        mergeChanges: state.mergeChanges.map(changeOf), indexChanges: state.indexChanges.map(changeOf),
        workingTreeChanges: state.workingTreeChanges.map(changeOf),
      };
    }),
    register('getRemoteSources', options => commands.executeCommand('git-base.api.getRemoteSources', options)),
  );
}

export async function activate(context) {
  const model = bridge.extension = new Model(context);
  const enablement = new EventEmitter();
  const isOn = () => workspace.getConfiguration('git').get('enabled', true) !== false;
  let enabled = isOn();
  const api = createApi(model);
  const need = () => { if (!enabled) throw new Error('Git model not found'); };
  context.subscriptions.push(model, new Contents(model), enablement, registerCommands(model, api), workspace.onDidChangeConfiguration(event => {
    if (event.affectsConfiguration('git.enabled') && enabled !== isOn()) enablement.fire(enabled = !enabled);
  }));
  // It keeps the places to clone from.
  await extensions.getExtension('vscode.git-base')?.activate();
  return Object.freeze({
    get enabled() { return enabled; },
    onDidChangeEnablement: enablement.event,
    async getGitPath() { need(); return (await model.start()).path; },
    async getRepositories() { need(); return api.repositories; },
    getAPI(wanted) {
      need();
      if (wanted !== 1) throw new Error(`No API version ${wanted} found.`);
      bridge.host?.wake();
      return api;
    },
  });
}
