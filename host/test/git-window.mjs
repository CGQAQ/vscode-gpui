// Plays the window for the Git extension. It runs the real Git, but only in
// folders of a test and with settings of its own.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, project } from './helpers.mjs';

export async function gitWindow(t, { settings = {}, env, files = ['test/git-api-fixture'] } = {}) {
  const p = project(t);
  const config = join(p.dir, 'gitconfig');
  const values = { 'user.name': 'Test', 'user.email': 'test@example.invalid', 'commit.gpgSign': 'false', 'core.autocrlf': 'false',
    'init.defaultBranch': 'main', 'protocol.file.allow': 'always' };
  writeFileSync(config, '');
  const gitEnv = { ...process.env, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: config, GIT_TERMINAL_PROMPT: '0',
    GIT_CEILING_DIRECTORIES: p.dir, LC_ALL: 'en_US.UTF-8' };
  const gitIn = (cwd, ...args) => execFileSync('git', args, { cwd, env: gitEnv, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  for (const [name, value] of Object.entries(values)) gitIn(p.dir, 'config', '--global', name, value);
  const git = (...args) => gitIn(p.root, ...args);
  git('init', '--template=');

  // Everything that the window would know or keep.
  const seen = { roots: [p.root], messages: {}, offers: [], runs: [], trashed: [], worktrees: [], selected: p.root, trash: true, open: [] };
  const answers = new Map();
  const row = root => ({
    root, selected: root === seen.selected, message: seen.messages[root] ?? '',
    revision: gitIn(root, 'status', '--porcelain=v2', '--branch', '-uall') + gitIn(root, 'for-each-ref') + gitIn(root, 'config', '--list', '--local'),
  });
  const children = new Map();
  const calls = {
    program: () => ({ path: 'git', version: gitIn(p.dir, '--version').replace('git version ', '') }),
    branchName: () => 'quick-fox',
    trash({ paths }) {
      if (!seen.trash) return undefined;
      seen.trashed.push(...paths);
      for (const path of paths) rmSync(path);
      return true;
    },
    message({ root, text }) { seen.messages[root] = text ?? 'template'; },
    worktreeCreated({ root, path }) { seen.worktrees.push([root, path]); },
    offer({ op, ...offer }) { seen.offers.push(offer); },
    stop({ id }) { children.get(id)?.kill(); },
    answer({ id, value }) { answers.get(id)(value); },
    run({ id, cwd, args, env, input, progress }) {
      seen.runs.push(args);
      const child = spawn('git', args, { cwd, env: { ...gitEnv, ...env, GIT_EDITOR: env.GIT_EDITOR ?? 'false' } });
      children.set(id, child);
      const parts = { stdout: [], stderr: [] };
      child.stdout.on('data', chunk => parts.stdout.push(chunk));
      child.stderr.on('data', chunk => {
        if (progress) h.send({ type: 'gitOutput', id, text: chunk.toString() });
        else parts.stderr.push(chunk);
      });
      child.stdin.end(input && Buffer.from(input, 'base64'));
      return new Promise(resolve => {
        child.on('error', () => resolve(undefined));
        child.on('close', code => resolve(code === null ? undefined : {
          code, stdout: Buffer.concat(parts.stdout).toString('base64'), stderr: Buffer.concat(parts.stderr).toString('base64'),
        }));
      });
    },
  };
  async function handle(event) {
    const reply = value => h.result(event, value, value !== undefined);
    if (event.type === 'gitRepositories') reply(seen.roots.filter(existsSync).map(row));
    else if (event.type === 'git') {
      const value = await calls[event.call.op](event.call);
      if (event.requestId) reply(value);
    } else if (event.type === 'nativeCommand' && event.id === 'git.openRepository') {
      seen.open.push(event.arg);
      const root = realpathSync.native(event.arg).replace(/^[A-Z]:/, drive => drive.toLowerCase());
      if (existsSync(join(root, '.git')) && !seen.roots.includes(root)) seen.roots.push(root);
      reply(true);
    } else return false;
    return true;
  }
  mkdirSync(join(p.dir, 'state'));
  const own = Object.entries(settings).map(([name, value]) => ['git.' + name, value]);
  writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(Object.fromEntries(own)));
  const types = ['gitRepositories', 'git'];
  const h = await launch(t, {
    ...p, env: { CODE_GPUI_BUILTIN_GIT: '1', CODE_GPUI_BUILTIN_EXTENSIONS: 'git-base', ...env },
    handle(event) {
      const is = types.includes(event.type) || event.type === 'nativeCommand' && event.id === 'git.openRepository';
      if (is) handle(event);
      return is;
    },
  }, ...files);
  let count = 0;
  return {
    ...p, h, git, gitIn, seen,
    write: (name, text) => writeFileSync(join(p.root, name), text),
    read: name => readFileSync(join(p.root, name), 'utf8'),
    async commit(message = 'base') {
      git('add', '-A');
      git('commit', '-qm', message);
    },
    /** Run a function in the extension. */
    async run(work, args) {
      h.send({ type: 'command', id: 'fixture.git.run', args: [String(work), args] });
      return h.message();
    },
    updated: event => h.send({ type: 'gitUpdated', ...event }),
    /** Ask what other extensions have registered. */
    async ask(what, question) {
      const id = ++count;
      let answer;
      answers.set(id, value => { answer = { value }; });
      h.send({ type: 'gitAsk', id, what, ...question });
      // Events only arrive while somebody waits for one.
      for (let tries = 0; !answer; tries++) {
        if (tries > 200) throw new Error('No answer about ' + what);
        await this.run(() => new Promise(resolve => setTimeout(resolve, 20)));
      }
      return answer.value;
    },
  };
}
