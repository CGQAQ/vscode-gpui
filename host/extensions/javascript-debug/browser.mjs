// Finds and starts browsers. The debugger talks to one through two pipes that
// nobody else can reach, so no port is open while a page is debugged.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readlinkSync, rmSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, isAbsolute, join, resolve } from 'node:path';
import { Shared } from './channel.mjs';
import { end, findProgram, variable } from './launch.mjs';

const WINDOWS = process.platform === 'win32', MAC = process.platform === 'darwin';

/** Each kind has editions. Their places are those of the setup programs. */
const KINDS = {
  chrome: {
    name: 'Chrome', variable: 'CHROME_PATH',
    windows: { stable: 'Google/Chrome', beta: 'Google/Chrome Beta', dev: 'Google/Chrome Dev', canary: 'Google/Chrome SxS' }, program: 'chrome.exe',
    mac: { stable: 'Google Chrome', beta: 'Google Chrome Beta', dev: 'Google Chrome Dev', canary: 'Google Chrome Canary' },
    linux: { stable: ['google-chrome-stable', 'google-chrome', 'chromium-browser', 'chromium'], beta: ['google-chrome-beta'], dev: ['google-chrome-unstable'], canary: ['google-chrome-canary'] },
  },
  msedge: {
    name: 'Edge', variable: 'EDGE_PATH',
    windows: { stable: 'Microsoft/Edge', beta: 'Microsoft/Edge Beta', dev: 'Microsoft/Edge Dev', canary: 'Microsoft/Edge SxS' }, program: 'msedge.exe',
    mac: { stable: 'Microsoft Edge', beta: 'Microsoft Edge Beta', dev: 'Microsoft Edge Dev', canary: 'Microsoft Edge Canary' },
    linux: { stable: ['microsoft-edge-stable', 'microsoft-edge'], beta: ['microsoft-edge-beta'], dev: ['microsoft-edge-dev'], canary: ['microsoft-edge-canary'] },
  },
  // The tabs of the app itself. Nobody has to find them.
  'editor-browser': { name: 'Integrated Browser' },
};

/** The kind of browser that a type of configurations means, such as `pwa-chrome`. */
export const kindOfBrowser = type => Object.keys(KINDS).find(kind => type === kind || type === 'pwa-' + kind);
export const nameOfBrowser = kind => KINDS[kind].name;

function editions(kind, env) {
  const about = KINDS[kind];
  if (WINDOWS) {
    const roots = ['ProgramFiles', 'ProgramFiles(x86)', 'LocalAppData'].map(name => variable(env, name)).filter(Boolean);
    return Object.entries(about.windows).flatMap(([edition, folder]) => roots.map(root => [edition, join(root, folder, 'Application', about.program)]));
  }
  if (MAC) {
    return Object.entries(about.mac).flatMap(([edition, name]) => ['/Applications', join(homedir(), 'Applications')]
      .map(root => [edition, join(root, name + '.app', 'Contents/MacOS', name)]));
  }
  const folders = (env.PATH ?? '').split(delimiter).filter(Boolean);
  return Object.entries(about.linux).flatMap(([edition, names]) => names.flatMap(name => folders.map(folder => [edition, join(folder, name)])));
}

/** The program of a browser. `wanted` is an edition such as `canary`, `*` for any, or a file. */
export function findBrowser(kind, wanted = '*', { env = process.env, cwd = '.' } = {}) {
  const { name, variable: own } = KINDS[kind];
  const isEdition = ['*', 'stable', 'beta', 'dev', 'canary'].includes(wanted);
  if (!isEdition) {
    const file = isAbsolute(wanted) ? wanted : findProgram(wanted, env, cwd);
    if (file && existsSync(file)) return file;
    throw new Error(`Unable to find ${name}: there is no program "${wanted}". Check the "runtimeExecutable" in your launch.json.`);
  }
  if (wanted === '*' && env[own] && existsSync(env[own])) return env[own];
  const found = editions(kind, env).find(([edition, file]) => (wanted === '*' || edition === wanted) && existsSync(file));
  if (found) return found[1];
  throw new Error(`Unable to find ${wanted === '*' || wanted === 'stable' ? name : `${name} ${wanted}`} on this computer. Install it, or set the "runtimeExecutable" in your launch.json.`);
}

/** Whether a browser uses a profile now. */
function isTaken(folder) {
  if (WINDOWS) {
    // Windows keeps it from being removed as long as the browser runs.
    try { rmSync(join(folder, 'lockfile'), { force: true }); return false; } catch { return true; }
  }
  let holder;
  try { holder = readlinkSync(join(folder, 'SingletonLock')); } catch { return false; }
  const pid = Number(/-(\d+)$/.exec(holder)?.[1]);
  try { return Boolean(pid) && process.kill(pid, 0); } catch { return false; }
}

const given = new Set();

/** A profile that no other browser uses, so that a second session gets one, too. */
export function freeProfile(folder) {
  for (let i = 1; ; i++) {
    const path = i === 1 ? folder : `${folder}-${i}`;
    if (given.has(path) || (existsSync(path) && isTaken(path))) continue;
    given.add(path);
    return { path, free: () => given.delete(path) };
  }
}

/** What the debugger wants of a browser: no first steps, no services, and no sleep in the background. */
const QUIET = ['--no-first-run', '--no-default-browser-check', '--disable-background-networking', '--disable-background-timer-throttling', '--disable-backgrounding-occluded-windows',
  '--disable-breakpad', '--disable-client-side-phishing-detection', '--disable-component-update', '--disable-default-apps', '--disable-renderer-backgrounding', '--disable-sync',
  '--metrics-recording-only', '--password-store=basic', '--use-mock-keychain'];

/** Starts a browser, and connects to it. */
export function startBrowser(file, { args = [], profile, port, defaults = true, env, cwd }) {
  mkdirSync(cwd, { recursive: true });
  const all = ['--remote-debugging-pipe', ...port ? ['--remote-debugging-port=' + port] : [], ...profile ? ['--user-data-dir=' + resolve(profile)] : [], ...defaults ? QUIET : [], ...args, 'about:blank'];
  const child = spawn(file, all, { cwd, env, detached: !WINDOWS, stdio: ['ignore', 'pipe', 'pipe', 'pipe', 'pipe'] });
  const [, , , to, from] = child.stdio;
  // Nobody needs what a browser writes, but it must not wait for a reader.
  child.stdout.resume();
  child.stderr.resume();
  const shared = new Shared(text => { if (!to.destroyed) to.write(text + '\0'); });
  to.on('error', () => {});
  from.on('error', () => {});
  let parts = [];
  from.on('data', data => {
    for (;;) {
      const at = data.indexOf(0);
      if (at < 0) return void parts.push(data);
      shared.receive(Buffer.concat([...parts, data.subarray(0, at)]).toString());
      parts = [];
      data = data.subarray(at + 1);
    }
  });
  const ended = new Promise(done => {
    child.on('error', error => done({ error }));
    child.on('exit', code => done({ code }));
  });
  void ended.then(() => shared.end());
  /** Lets the browser end by itself, and then ends it. */
  shared.close = async () => {
    if (child.exitCode !== null || child.signalCode) return;
    void shared.root.tell('Browser.close');
    const late = setTimeout(() => end(child.pid), 1500);
    await ended;
    clearTimeout(late);
  };
  return { shared, ended, pid: child.pid };
}
