// Starts programs for the debugger, and hears of every Node program that they
// start in turn.
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { delimiter, extname, isAbsolute, join, resolve } from 'node:path';

const WINDOWS = process.platform === 'win32';
export const NAME = 'CODE_GPUI_JAVASCRIPT_DEBUG';
export const BOOTLOADER = join(import.meta.dirname, 'bootloader.cjs').replaceAll('\\', '/');
// Without the second one, each program writes the address of its inspector.
export const OPTIONS = `--require "${BOOTLOADER}" --inspect-publish-uid=http`;

/** The line where a program says that it loads a file with a source map. */
export const announcement = () => readFileSync(BOOTLOADER, 'utf8').split('\n').findIndex(line => line.includes('The debugger stops here'));

/** A new address that programs can reach. */
export function newAddress() {
  const name = 'code-gpui-js-debug-' + randomBytes(8).toString('hex');
  return WINDOWS ? '\\\\.\\pipe\\' + name : join(tmpdir(), name + '.sock');
}

/** The variables that make Node programs tell their address. */
export function variables(address, { existing = '', once, follow, ...filter } = {}) {
  return {
    NODE_OPTIONS: existing.includes(BOOTLOADER) ? existing : [existing.trim(), OPTIONS].filter(Boolean).join(' '),
    [NAME]: JSON.stringify({ address, options: OPTIONS, once, follow, ...filter }),
  };
}

/**
 * Listens for programs. `found` gets what a program says about itself. The
 * program waits until it is done.
 */
export function listenFor(address, found, passes = () => {}) {
  return new Promise((ready, failed) => {
    const sockets = new Set();
    const server = createServer(socket => {
      let text = '';
      sockets.add(socket);
      socket.on('error', () => {}).on('close', () => sockets.delete(socket));
      socket.setEncoding('utf8').on('data', async part => {
        text += part;
        if (!text.endsWith('\0')) return;
        const about = JSON.parse(text.slice(0, -1));
        text = '';
        if (about.passes) return passes(about, socket);
        try { await found(about); } catch { /* The program goes on alone. */ }
        if (!socket.destroyed) socket.write(Buffer.from([0]));
      });
    });
    server.on('error', failed);
    server.listen(address, () => ready({
      address,
      close() {
        server.close();
        for (const socket of sockets) socket.destroy();
      },
    }));
  });
}

/** What a variable is, where Windows doesn't care about large letters. */
export function variable(env, name) {
  if (!WINDOWS) return env[name];
  const key = Object.keys(env).findLast(key => key.toUpperCase() === name.toUpperCase());
  return key && env[key];
}

const isFile = path => { try { return statSync(path).isFile(); } catch { return false; } };

/** The file of a program that is on the path, or that has a path itself. */
export function findProgram(name, env, cwd) {
  const endings = WINDOWS && !extname(name) ? (variable(env, 'PATHEXT') ?? '.EXE;.CMD;.BAT').split(';') : [''];
  const withEnding = path => endings.map(ending => path + ending.toLowerCase()).find(isFile);
  if (isAbsolute(name) || /[\\/]/.test(name)) return withEnding(resolve(cwd, name));
  // A tool of the project counts first, such as `tsx`.
  const folders = [join(cwd, 'node_modules/.bin'), ...(variable(env, 'PATH') ?? '').split(delimiter)];
  for (const folder of folders) {
    const found = folder && withEnding(join(folder.replaceAll('"', ''), name));
    if (found) return found;
  }
}

/** The variables of a file such as `.env`. */
export function readEnvironment(path) {
  if (!existsSync(path)) throw new Error(`Can't load environment variables from file ${path}: it doesn't exist.`);
  const env = {};
  for (const row of readFileSync(path, 'utf8').replace(/^\uFEFF/, '').split(/\r?\n/)) {
    const [, name, value = ''] = /^\s*(?:export\s+)?([\w.-]+)\s*=\s*(.*?)\s*$/.exec(row) ?? [];
    if (!name) continue;
    const [, quote, inside] = /^(["'`])([\s\S]*?)\1/.exec(value) ?? [];
    env[name] = !quote ? value.replace(/\s+#.*$/, '') : quote === '"' ? inside.replace(/\\n/g, '\n') : inside;
  }
  return env;
}

/** The words of a command line. */
export function words(text) {
  return (text.match(/(?:"(?:\\"|[^"])*"|'[^']*'|[^\s"'])+/g) ?? [])
    .map(word => word.replace(/"((?:\\"|[^"])*)"|'([^']*)'/g, (_, double, single) => double?.replaceAll('\\"', '"') ?? single));
}

// How Windows' own shell reads the words of a batch file. It must not see the
// quotes as its own, or it would replace variables between them.
const guard = text => text.replace(/[()\][%!^"`<>&|;, *?]/g, '^$&');
const shellWord = word => guard(`"${word.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\*)$/, '$1$1')}"`);

/** Starts a program whose streams the debugger reads. One that `shows` a window has no console of its own to hide. */
export function start(file, args, { cwd, env, shows = false }) {
  const options = { cwd, env, windowsHide: !shows, detached: !WINDOWS, stdio: ['pipe', 'pipe', 'pipe'] };
  if (WINDOWS && /\.(cmd|bat)$/i.test(file)) {
    // Node doesn't start these by itself.
    const line = [guard(file), ...args.map(shellWord)].join(' ');
    return spawn(variable(env, 'ComSpec') ?? 'cmd.exe', ['/d', '/s', '/c', `"${line}"`], { ...options, windowsVerbatimArguments: true });
  }
  return spawn(file, args, options);
}

/** Ends a program and all that it has started. */
export function end(pid, gently) {
  if (!pid) return;
  if (WINDOWS) {
    const ended = spawn('taskkill', ['/pid', String(pid), '/T', ...(gently ? [] : ['/F'])], { windowsHide: true, stdio: 'ignore' });
    ended.on('error', () => { try { process.kill(pid); } catch { /* It has ended. */ } });
    return;
  }
  const signal = gently ? 'SIGTERM' : 'SIGKILL';
  // The first is the group of a program that the debugger has started.
  for (const which of [-pid, pid]) {
    try { return void process.kill(which, signal); } catch { /* There is no such group, or it has ended. */ }
  }
}
