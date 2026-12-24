// What other extensions add to Git: logins, rules for branches, places to clone
// from, and commands after a commit. The window asks for most of it.
import { Disposable, EventEmitter, Uri, commands } from 'vscode';
import picomatch from 'picomatch';
import { GitErrorCodes } from 'vs-git/api/git.constants.ts';
import { GitBaseApi } from 'vs-git/git-base.ts';
import { pathEquals } from 'vs-git/util.ts';
import bridge from './bridge.cjs';

// What Git.push of VS Code reads out of the text.
const pushErrors = [
  [/! \[rejected\].*\(stale info\)/, GitErrorCodes.ForcePushWithLeaseRejected],
  [/! \[rejected\].*\(remote ref updated since checkout\)/, GitErrorCodes.ForcePushWithLeaseIfIncludesRejected],
  [/^error: failed to push some refs to\b/m, GitErrorCodes.PushRejected],
  [/Permission.*denied/, GitErrorCodes.PermissionDenied],
  [/Could not read from remote repository/, GitErrorCodes.RemoteConnectionError],
  [/^fatal: The current branch .* has no upstream branch/, GitErrorCodes.NoUpstreamBranch],
];

const list = value => Array.isArray(value) ? value : [];
const text = value => typeof value === 'string' ? value : undefined;

export class Providers {
  #credentials = new Set();
  #pushErrors = new Set();
  #commands = new Set();
  #publishers = new Set();
  #details = new Set();
  #protection = [];
  #sources = 0;
  #published = new EventEmitter();
  onDidPublish = this.#published.event;

  constructor(model) { this.model = model; }

  #add(set, provider, tell) {
    set.add(provider);
    if (tell) this.tell();
    return new Disposable(() => {
      if (set.delete(provider) && tell) this.tell();
    });
  }

  registerCredentialsProvider(provider) { return this.#add(this.#credentials, provider, true); }
  registerPushErrorHandler(handler) { return this.#add(this.#pushErrors, handler, true); }
  registerPostCommitCommandsProvider(provider) { return this.#add(this.#commands, provider, true); }
  registerRemoteSourcePublisher(publisher) { return this.#add(this.#publishers, publisher, true); }
  registerSourceControlHistoryItemDetailsProvider(provider) { return this.#add(this.#details, provider, true); }

  registerRemoteSourceProvider(provider) {
    const all = [GitBaseApi.getAPI().registerRemoteSourceProvider(provider)];
    if (provider.publishRepository) all.push(this.registerRemoteSourcePublisher(provider));
    this.#sources++;
    this.tell();
    return new Disposable(() => {
      if (!all.length) return;
      for (const one of all.splice(0)) one.dispose();
      this.#sources--;
      this.tell();
    });
  }

  registerBranchProtectionProvider(root, provider) {
    const entry = { root, provider };
    this.#protection.push(entry);
    const listener = provider.onDidChangeBranchProtection(uri => {
      if (pathEquals(uri.fsPath, root.fsPath)) this.tell();
    });
    this.tell();
    return new Disposable(() => {
      const at = this.#protection.indexOf(entry);
      if (at < 0) return;
      this.#protection.splice(at, 1);
      listener.dispose();
      this.tell();
    });
  }

  #rules(root) {
    const own = this.#protection.filter(entry => pathEquals(entry.root.fsPath, root));
    return own.flatMap(({ provider }) => list(provider.provideBranchProtection())).map(({ remote, rules }) => ({
      remote, rules: list(rules).map(({ include, exclude }) => ({ include: list(include), exclude: list(exclude) }))
        .filter(({ include, exclude }) => include.length || exclude.length),
    })).filter(({ remote, rules }) => remote && rules.length);
  }

  /** Whether the settings, or a rule of an extension for the remote, protect a branch. */
  isProtected(repository, branch) {
    if (!branch?.name) return false;
    const setting = repository.setting('branchProtection', []);
    const names = (Array.isArray(setting) ? setting : [setting]).map(name => text(name)?.trim()).filter(Boolean);
    if (names.length && picomatch(names)(branch.name)) return true;
    const remote = branch.upstream?.remote;
    // The last provider for a remote counts.
    const { rules = [] } = this.#rules(repository.root).findLast(entry => entry.remote === remote) ?? {};
    return rules.some(({ include, exclude }) =>
      (!include.length || picomatch(include)(branch.name)) && !(exclude.length && picomatch(exclude)(branch.name)));
  }

  /** What the first provider that knows something says about commits. */
  async #detail(ask) {
    for (const provider of this.#details) {
      try {
        const found = await ask(provider);
        if (found) return found;
      } catch { /* Another one may know it. */ }
    }
  }

  /** Addresses of the pictures of authors, by commit. */
  async avatars(repository, { commits }) {
    const found = await this.#detail(provider => provider.provideAvatar(repository.api, { commits, size: 20 }));
    const known = found instanceof Map ? commits.map(({ hash }) => [hash, text(found.get(hash))]) : [];
    return Object.fromEntries(known.filter(([, address]) => address));
  }

  /** Commands for a commit, and its message with links. */
  async commitDetails(repository, { hash, message }) {
    const [buttons, linked] = await Promise.all([
      this.#detail(provider => provider.provideHoverCommands(repository.api)),
      this.#detail(provider => provider.provideMessageLinks(repository.api, message)),
    ]);
    return {
      message: text(linked),
      commands: list(buttons).filter(button => text(button?.command) && text(button.title)).map(button => ({
        command: button.command, title: button.title, tooltip: text(button.tooltip),
        arguments: [...list(button.arguments), hash],
      })),
    };
  }

  /** Tell the window what it can ask for. */
  tell() {
    const after = repository => [...this.#commands].flatMap(provider => {
      try { return list(provider.getCommands(repository.api)); } catch { return []; }
    }).filter(command => text(command?.command) && text(command.title))
      .map(({ command, title, tooltip }) => ({ command, title, tooltip: text(tooltip) }));
    bridge.host?.offer({
      sources: this.#sources > 0,
      credentials: this.#credentials.size > 0,
      pushErrors: this.#pushErrors.size > 0,
      details: this.#details.size > 0,
      publishers: [...this.#publishers].map(({ name, icon }) => ({ name, icon: text(icon) })),
      repositories: this.model.all().map(repository => ({
        root: repository.root, protection: this.#rules(repository.root), after: after(repository),
      })),
    });
  }

  async credentials(address) {
    const uri = Uri.parse(address);
    for (const provider of this.#credentials) {
      try {
        const found = await provider.getCredentials(uri);
        if (found) return { username: String(found.username), password: String(found.password) };
      } catch { /* Another one may know it. */ }
    }
  }

  async handlePushError(repository, name, target, error) {
    const remote = repository.values.remotes.find(remote => remote.name === name);
    if (!remote) return false;
    for (const handler of this.#pushErrors) {
      if (await handler.handlePushError(repository.api, remote, target, error)) return true;
    }
    return false;
  }

  /** A push of the window has failed. */
  pushFailed(repository, { remote, target, stdout, stderr }) {
    const code = pushErrors.find(([text]) => text.test(stderr))?.[1];
    const error = Object.assign(new Error('Failed to execute git'), { stdout, stderr, gitErrorCode: code, gitCommand: 'push' });
    return this.handlePushError(repository, remote, target, error);
  }

  pickSource() {
    return GitBaseApi.getAPI().pickRemoteSource({
      providerLabel: provider => `Clone from ${provider.name}`, urlLabel: 'Clone from URL',
    });
  }

  async publish(repository, at) {
    const publisher = [...this.#publishers][at];
    if (!publisher) return false;
    await publisher.publishRepository(repository.api);
    await repository.load();
    this.published(repository, repository.values.HEAD?.name);
    return true;
  }

  published(repository, branch) { this.#published.fire({ repository: repository.api, branch }); }

  runAfterCommit(repository, command) { return commands.executeCommand(command, repository.api); }

  dispose() { this.#published.dispose(); }
}
