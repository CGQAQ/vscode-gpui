// Git and SSH start a program when they need a password or somebody who
// writes a message. That program, `helper.cjs`, comes here, and the window asks.
import { randomBytes, timingSafeEqual } from 'node:crypto';
import { chmodSync, existsSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const isWindows = process.platform === 'win32';
const MOST = 64 * 1024;
const PATIENCE = 5000;

/** What the window writes for a program that it doesn't know. */
const HERE = '?';
const names = ['GIT_ASKPASS', 'SSH_ASKPASS', 'GIT_EDITOR'];
const kinds = new Set(['https', 'ssh', 'edit']);

const slashes = path => isWindows ? path.replaceAll('\\', '/') : path;
const script = kind => `#!/bin/sh
# Asks in the window that has started Git.
MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' exec "$CODE_GPUI_GIT_NODE" "$CODE_GPUI_GIT_HELPER" ${kind} "$1"
`;
const same = (one, other) => one.length === other.length && timingSafeEqual(Buffer.from(one), Buffer.from(other));

export function createAsking({ tell, folder }) {
  const secrets = new Map(), questions = new Map();
  let door, count = 0;

  function open() {
    const name = 'code-gpui-git-' + randomBytes(12).toString('hex');
    const address = isWindows ? '\\\\.\\pipe\\' + name : join(process.env.XDG_RUNTIME_DIR || tmpdir(), name + '.sock');
    const server = createServer(serve).on('error', () => {});
    const listening = new Promise((resolve, reject) => {
      server.once('error', reject).listen(address, () => {
        // Nobody else can open it.
        if (!isWindows) chmodSync(address, 0o600);
        resolve();
      });
    });
    listening.catch(() => {});
    const scripts = ['askpass.sh', 'ssh-askpass.sh'].map((name, i) => {
      const path = join(folder, name);
      if (!existsSync(path)) writeFileSync(path, script(i ? 'ssh' : 'https'), { mode: 0o700 });
      return slashes(path);
    });
    return { address, server, scripts };
  }

  function serve(socket) {
    let text = '';
    const timer = setTimeout(() => socket.destroy(), PATIENCE);
    socket.setEncoding('utf8').on('error', () => {}).on('data', data => {
      if ((text += data).length > MOST) return void socket.destroy();
      const [line, more] = text.split('\n', 2);
      if (more === undefined) return;
      clearTimeout(timer);
      socket.removeAllListeners('data').resume();
      let question;
      try { question = JSON.parse(line); } catch { /* It is no helper. */ }
      const { secret, kind, text: asked } = question ?? {};
      const run = typeof secret === 'string' ? [...secrets].find(([, known]) => same(known, secret))?.[0] : undefined;
      if (run === undefined || !kinds.has(kind) || typeof asked !== 'string') return void socket.destroy();
      const ask = ++count;
      questions.set(ask, { run, socket });
      socket.on('close', () => { if (questions.delete(ask)) tell({ gone: ask }); });
      tell({ ask, run, kind, text: isWindows && kind === 'edit' ? '/' + slashes(asked) : asked });
    });
  }

  return {
    wants: env => names.some(name => env?.[name] === HERE),
    /** The run may ask. Its names lead to the window. */
    prepare(run, env) {
      door ??= open();
      const secret = randomBytes(32).toString('hex'), [login, ssh] = door.scripts;
      secrets.set(run, secret);
      Object.assign(env, {
        CODE_GPUI_GIT_NODE: slashes(process.execPath), CODE_GPUI_GIT_HELPER: slashes(join(folder, 'helper.cjs')),
        CODE_GPUI_GIT_ADDRESS: door.address, CODE_GPUI_GIT_SECRET: secret,
      });
      const own = { GIT_ASKPASS: login, SSH_ASKPASS: ssh, GIT_EDITOR: '"$CODE_GPUI_GIT_NODE" "$CODE_GPUI_GIT_HELPER" edit' };
      for (const name of names) if (env[name] === HERE) env[name] = own[name];
    },
    /** `text` is missing if somebody doesn't want to answer. */
    answer({ ask, text }) {
      const question = questions.get(ask);
      questions.delete(ask);
      question?.socket.end(JSON.stringify({ text: text ?? null }) + '\n');
    },
    /** Git has ended, and nobody needs its questions any more. */
    forget(run) {
      secrets.delete(run);
      for (const [ask, question] of questions) if (question.run === run) {
        questions.delete(ask);
        question.socket.destroy();
        tell({ gone: ask });
      }
    },
    dispose() {
      for (const { socket } of questions.values()) socket.destroy();
      door?.server.close();
      if (door && !isWindows) rmSync(door.address, { force: true });
    },
  };
}
