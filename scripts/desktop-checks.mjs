// Run from a source checkout with a built host and a smoke-enabled binary.
// The binary loads fixture files from the source tree where it was compiled.
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { cp, mkdir, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { machine, release, tmpdir } from 'node:os';
import { basename, delimiter, dirname, join, resolve } from 'node:path';
import { probes, selection } from './desktop-probes.mjs';
import { archive, root as sourceRoot, sha256 } from '../host/code-oss.mjs';
import { unpack } from '../host/unpack.mjs';

const root = resolve(import.meta.dirname, '..');
const windows = process.platform === 'win32';
const usage = [
  'node scripts/desktop-checks.mjs [--binary FILE] [--area LIST | --probe LIST]',
  '    [--jobs 1] [--timeout-ms 320000] [--report NEW.json] [--pictures FOLDER] [--reader] [--drawn] [--verbose] [--list]',
  'Build with cargo build --features smoke and build host/dist first.',
  'Use --binary to select a smoke build, including a staged bin/code-gpui.exe.',
  'Areas: ' + [...new Set(probes.map(p => p.area))].join(', '),
  'Use --list for a headless plan with all probe IDs. It never runs or credits a desktop check.',
  'Select comma-separated areas or exact IDs, for example --area git,editor or --probe GIT_MERGE.',
  '--jobs runs several workflows at a time, up to 16. One that fails then runs again by itself.',
  '--pictures keeps what each workflow has drawn, in a folder with its ID.',
  '--reader reads the window as a screen reader does, and stops where a button has no name.',
  '--drawn shows pages as on Linux, where an installed browser draws them.',
  'JSON goes to stdout. Progress goes to stderr. --verbose also writes native output to stderr.',
].join('\n');

export function parse(argv) {
  const result = {
    binary: resolve(root, process.env.CARGO_TARGET_DIR || 'target', 'debug', windows ? 'code-gpui.exe' : 'code-gpui'),
    timeoutMs: 320000, jobs: 1, areas: [], ids: [], list: false, reader: false, drawn: false, verbose: false
  };
  for (let i = 0; i < argv.length; i++) {
    const flag = argv[i];
    if (flag === '--list') { result.list = true; continue; }
    if (flag === '--reader') { result.reader = true; continue; }
    if (flag === '--drawn') { result.drawn = true; continue; }
    if (flag === '--verbose') { result.verbose = true; continue; }
    const arg = argv[++i];
    if (!arg || arg.startsWith('--')) throw new Error('Missing value or unsupported option ' + flag);
    switch (flag) {
      case '--binary': result.binary = resolve(arg); break;
      case '--report': result.report = resolve(arg); break;
      case '--pictures': result.pictures = resolve(arg); break;
      case '--area': result.areas.push(...arg.split(',')); break;
      case '--probe': result.ids.push(...arg.split(',')); break;
      case '--timeout-ms':
        if (!/^\d+$/.test(arg) || +arg < 1000 || +arg > 600000) throw new Error('Timeout must be 1000–600000 ms');
        result.timeoutMs = +arg;
        break;
      case '--jobs':
        if (!/^\d+$/.test(arg) || +arg < 1 || +arg > 16) throw new Error('Jobs must be 1–16');
        result.jobs = +arg;
        break;
      default: throw new Error('Unknown option ' + flag);
    }
  }
  return result;
}

// SETI expects an unpacked theme directory. Use the archive already pinned
// and downloaded for the extension host. No extension from the user's profile
// or environment is eligible for the smoke test.
async function setiFixture(dir) {
  const bundle = join(root, 'host', archive);
  const hash = createHash('sha256');
  for await (const block of createReadStream(bundle)) hash.update(block);
  if (hash.digest('hex') !== sha256) throw new Error('Invalid Code OSS archive for Seti.');
  const path = sourceRoot + '/extensions/theme-seti';
  unpack([path], dir);
  return join(dir, path);
}

// The resolver of `host/test/remote-fixture` starts this server.
async function otherComputer(dir) {
  const { buildServer } = await import('../host/build-server.mjs');
  const there = join(dir, 'there');
  await mkdir(join(there, 'files'), { recursive: true });
  return { CODE_GPUI_TEST_SERVER: await buildServer(), CODE_GPUI_TEST_THERE: there };
}

// It ends with its extension, and so with a window that loads again. This
// one stays for the whole workflow.
export async function serverBeside(env) {
  const { default: { startServer } } = await import('../host/test/remote-fixture/server.cjs');
  const running = await startServer({ server: env.CODE_GPUI_TEST_SERVER, dir: env.CODE_GPUI_TEST_THERE });
  env.CODE_GPUI_TEST_ADDRESS = `${running.port} ${running.token}`;
  return running;
}

// No inherited probe flags, credentials, Git overrides or Node startup hooks.
// Keep only platform launch requirements and use a private root even for
// the app's own temporary workspaces, browser caches and target/smoke images.
export async function environment(dir, flag) {
  const env = {};
  for (const key of ['SystemRoot', 'WINDIR', 'ComSpec', 'PATHEXT', 'ProgramData', 'ProgramFiles',
    'ProgramFiles(x86)', 'SystemDrive', 'PROCESSOR_ARCHITECTURE', 'LANG', 'LC_ALL', 'TZ']) {
    if (process.env[key]) env[key] = process.env[key];
  }
  const [home, temp, profile, config, cache, data] = await Promise.all(
    ['home', 'tmp', 'profile', 'config', 'cache', 'data'].map(async name => {
      const path = join(dir, name);
      await mkdir(path);
      return path;
    }));
  Object.assign(env, {
    PATH: [dirname(process.execPath), process.env.PATH].filter(Boolean).join(delimiter),
    HOME: home, USERPROFILE: home, TMPDIR: temp, TMP: temp, TEMP: temp,
    XDG_CONFIG_HOME: config, XDG_CACHE_HOME: cache, XDG_DATA_HOME: data,
    CODE_GPUI_DATA_DIR: profile, CODE_GPUI_NODE: process.execPath,
  });
  if (process.platform === 'linux') {
    // The way to the screen, and nothing of the session: no settings, no secrets and no notifications.
    for (const key of ['DISPLAY', 'WAYLAND_DISPLAY', 'XAUTHORITY', 'XDG_RUNTIME_DIR', 'XDG_SESSION_TYPE',
      'LD_LIBRARY_PATH', 'VK_DRIVER_FILES', 'VK_ICD_FILENAMES', 'CODE_GPUI_BROWSER']) {
      if (process.env[key]) env[key] = process.env[key];
    }
    env.DBUS_SESSION_BUS_ADDRESS = 'disabled:';
  }
  if (windows) {
    Object.assign(env, { APPDATA: config, LOCALAPPDATA: data });
    // Edge ends without them. Each account has these folders.
    for (const name of ['Local', 'Roaming']) await mkdir(join(home, 'AppData', name), { recursive: true });
  } else Object.assign(env, { SHELL: '/bin/bash', ZDOTDIR: home });
  if (flag === 'CODE_GPUI_LOCALIZATION_PROBE') env.CODE_GPUI_LOCALE = 'fr';
  // Without a camera, a page would hear that there is none, not that it may not use it.
  if (flag === 'CODE_GPUI_PAGE_RIGHTS_PROBE') env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--use-fake-device-for-media-stream';
  if (/^CODE_GPUI_REMOTE_(CHANGES|CODE|CONNECTION|DEBUG|DEBUGGERS|DROPS|EDITORS|EXTENSION_SHELLS|EXTENSIONS|FOLDER|FOLDERS|GIT|HISTORY|INSTALLS|JUMPS|MEDIA|NOTEBOOKS|PORTS|REFACTOR|RENDERERS|SEARCH|SESSIONS|SETTINGS|SNIPPETS|SUGGESTIONS|TASKS|TERMINALS|UPDATES|WINDOWS|WORKSPACE)_PROBE$/.test(flag)) Object.assign(env, await otherComputer(dir));
  if (flag) env[flag] = flag === 'CODE_GPUI_SETI_PROBE' ? await setiFixture(dir) : '1';
  return env;
}

function terminate(child) {
  if (!child.pid || child.exitCode !== null || child.signalCode !== null) return;
  if (windows) {
    const kill = join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'taskkill.exe');
    const result = spawnSync(kill, ['/PID', String(child.pid), '/T', '/F'],
      { stdio: 'ignore', windowsHide: true, timeout: 5000 });
    if (result.status === 0) return;
  } else {
    try { process.kill(-child.pid, 'SIGKILL'); return; } catch { /* exited or no group */ }
  }
  child.kill('SIGKILL');
}

export async function isolated(binary, args, { timeoutMs, signal, verbose, flag, vars, reader, drawn, pictures }) {
  // One workflow runs in a folder with a letter that is not ASCII, as VS Code tests it.
  const name = flag === 'CODE_GPUI_SCENARIOS_PROBE' ? 'gpui-ø-' : 'gpui-';
  const dir = await mkdtemp(join(await realpath(tmpdir()), name));
  let beside;
  try {
    const env = { ...await environment(dir, flag), ...vars };
    if (reader) env.CODE_GPUI_SMOKE_READER = '1';
    if (drawn) env.CODE_GPUI_DRAWN_PAGES = '1';
    if (/^CODE_GPUI_REMOTE_(CODE|FOLDERS|SESSIONS|WORKSPACE)_PROBE$/.test(flag)) beside = await serverBeside(env);
    signal?.throwIfAborted();
    return await new Promise((resolveRun, reject) => {
      const child = spawn(binary, args, { env, cwd: dir, detached: !windows, stdio: ['ignore', 'pipe', 'pipe'] });
      const data = { stdout: '', stderr: '' };
      let reason, deadline;
      const stop = message => {
        if (reason) return;
        reason = message;
        deadline = setTimeout(() => {
          child.unref();
          reject(new Error('Native process did not acknowledge termination.'));
        }, 5000);
        terminate(child);
        // A descendant can hold a pipe open after the editor has exited.
        child.stdout.destroy();
        child.stderr.destroy();
      };
      const cancel = () => stop('interrupted');
      signal?.addEventListener('abort', cancel, { once: true });
      const timer = setTimeout(() => stop('timeout'), timeoutMs);
      for (const stream of ['stdout', 'stderr']) {
        child[stream].setEncoding('utf8').on('data', chunk => {
          if (verbose) process.stderr.write(chunk);
          if (data[stream].length + chunk.length > 1024 * 1024) stop('output limit exceeded');
          else data[stream] += chunk;
        });
      }
      child.on('error', reject);
      child.once('close', (code, signalName) => {
        clearTimeout(timer);
        clearTimeout(deadline);
        signal?.removeEventListener('abort', cancel);
        resolveRun({ ...data, code, signal: signalName, reason });
      });
    });
  } finally {
    await beside?.stop();
    // Also those of a workflow that failed. Not every one draws something.
    if (pictures) await cp(join(dir, 'target', 'smoke'), pictures, { recursive: true }).catch(() => {});
    await rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

const markers = new Set(probes.map(p => p.marker));
export function evaluate(row, result) {
  if (result.reason) return result.reason;
  if (result.signal || result.code !== 0) return 'native process failed';
  const lines = stream => result[stream].split(/\r?\n/);
  if (lines('stderr').some(line => /panicked at|Workbench smoke test failed/.test(line))) return 'native assertion failed';
  const matches = ['stdout', 'stderr'].flatMap(stream =>
    lines(stream).filter(line => markers.has(line)).map(line => ({ stream, line })));
  if (matches.length !== 1 || matches[0].line !== row.marker || matches[0].stream !== row.stream) {
    return 'missing, duplicate or unexpected completion line';
  }
}

// A package name, a script or a --version response alone is not native evidence.
async function identify(binary) {
  let format;
  const hash = createHash('sha256');
  for await (const block of createReadStream(binary)) {
    format ??= block.subarray(0, 4).toString('hex');
    hash.update(block);
  }
  const known = { win32: ['4d5a'], linux: ['7f454c46'] }[process.platform] ?? ['cffaedfe', 'cafebabe', 'cafebabf'];
  if (!known.some(start => format?.startsWith(start))) {
    throw new Error('Expected a native Code GPUI executable.');
  }
  return { name: basename(binary), sha256: hash.digest('hex') };
}

export function totals(mode, checks) {
  const count = status => checks.filter(c => c.status === status).length;
  const desktop = mode === 'desktop';
  const passed = desktop ? checks.filter(c => c.status === 'passed' && c.launched).length : 0;
  const failed = desktop ? checks.filter(c => c.status === 'failed' && c.launched).length : 0;
  const skipped = count('skipped');
  const unrun = checks.length - passed - failed - skipped;
  return {
    selected: checks.length, passed, failed, skipped, unrun,
    repeated: checks.filter(c => c.firstError).length,
    desktopRuns: desktop ? checks.filter(c => c.launched).length : 0,
    verified: desktop && passed > 0 && !failed && !unrun
  };
}

// An individual pass may verify a selection. Full coverage requires every
// known probe to have run on the same checked binary, without any skips.
export function coverage(mode, checks) {
  const areas = {};
  for (const area of new Set(probes.map(p => p.area))) {
    const rows = checks.filter(row => row.area === area);
    if (!rows.length) continue;
    areas[area] = { available: probes.filter(p => p.area === area).length, ...totals(mode, rows) };
  }
  const passed = new Set(checks.filter(row => row.launched && row.status === 'passed').map(row => row.id));
  return {
    areas,
    available: probes.length,
    complete: mode === 'desktop' && probes.length === checks.length && probes.every(p => passed.has(p.id))
  };
}

/** The end of what a workflow has said. That is where it tells what went wrong. */
const lastWords = ({ stdout, stderr }) => (stdout + stderr).trimEnd().split(/\r?\n/).slice(-20).map(line => line.slice(0, 2000));

export async function execute(checks, invoke, completed = () => {}, jobs = 1) {
  let failure;
  const work = async rows => {
    for (const row of rows) {
      if (failure) return;
      const start = performance.now();
      const result = await invoke(row);
      row.durationMs = Math.round(performance.now() - start);
      row.launched = true;
      row.exitCode = result.code;
      row.signal = result.signal;
      row.error = evaluate(row, result);
      row.status = row.error ? 'failed' : 'passed';
      row.output = row.error && lastWords(result);
      completed(row, result);
    }
  };
  const side = async (rows, count) => {
    const waiting = rows.values();
    // One that can't go on ends the run once the others have cleaned up.
    await Promise.all(Array.from({ length: count }, () => work(waiting).catch(error => { failure ??= { error }; })));
    if (failure) throw failure.error;
  };
  await side(checks.filter(row => !row.skip), jobs);
  // Some steps wait for a few seconds only, which can be too short on a busy computer.
  const again = jobs > 1 ? checks.filter(row => row.status === 'failed') : [];
  for (const row of again) {
    row.firstError = row.error;
    row.firstOutput = row.output;
  }
  await side(again, 1);
}

async function run(options, signal) {
  const checks = selection(process.platform, options.areas, options.ids);
  const cargo = await readFile(join(root, 'Cargo.toml'), 'utf8');
  const version = cargo.match(/^version = "([^"]+)"/m)?.[1];
  if (!version) throw new Error('Cannot determine the workspace release.');
  const summary = {
    schema: 1, mode: options.list ? 'plan' : 'desktop', platform: process.platform,
    machine: machine(), osRelease: release(), node: process.version, workspaceRelease: version,
    startedAt: new Date().toISOString(), timeoutMs: options.timeoutMs, jobs: options.jobs, checks
  };
  const started = performance.now();
  if (!options.list) {
    try {
      if (!['darwin', 'linux', 'win32'].includes(process.platform)) throw new Error('Desktop checks require macOS, Windows or Linux.');
      if (!checks.some(row => !row.skip)) throw new Error('No runnable probes selected.');
      const binary = await realpath(options.binary);
      summary.binary = await identify(binary);
      // The output of several at a time would mix. Write it when each one ends.
      const alone = options.jobs === 1;
      const config = { timeoutMs: options.timeoutMs, signal, verbose: options.verbose && alone };
      const preflight = await isolated(binary, ['--version'], config);
      if (preflight.code || preflight.reason || preflight.signal) throw new Error('Native version check failed.');
      summary.binary.release = preflight.stdout.trim().match(/^Code GPUI (\d+\.\d+\.\d+)$/)?.[1] ?? null;
      if (summary.binary.release !== version) throw new Error('Native release does not match Cargo.toml.');
      await execute(checks, async row => {
        signal.throwIfAborted();
        console.error('Checking ' + row.id);
        return isolated(binary, ['--smoke-test'], {
          ...config, flag: row.flag, reader: options.reader, drawn: options.drawn,
          pictures: options.pictures && join(options.pictures, row.id),
        });
      }, (row, result) => {
        if (options.verbose && !alone) process.stderr.write(result.stdout + result.stderr);
        console.error(row.id + ' ' + row.status + (row.error ? ' (' + row.error + ')' : ''));
      }, options.jobs);
      signal.throwIfAborted();
      if ((await identify(binary)).sha256 !== summary.binary.sha256) throw new Error('Native executable changed during verification.');
      signal.throwIfAborted();
    } catch (error) {
      summary.error = signal.aborted ? 'interrupted' : (error.code || error.message);
    }
    for (const row of checks) if (row.status === 'pending') row.status = 'unrun';
  }
  summary.durationMs = Math.round(performance.now() - started);
  Object.assign(summary, totals(summary.mode, checks), coverage(summary.mode, checks));
  if (summary.error) summary.verified = summary.complete = false;
  return summary;
}

if (import.meta.main) {
  if (process.argv[2] === '--help') console.log(usage);
  else {
    const controller = new AbortController();
    const cancel = () => controller.abort();
    process.on('SIGINT', cancel);
    process.on('SIGTERM', cancel);
    try {
      const options = parse(process.argv.slice(2));
      const report = await run(options, controller.signal);
      const json = JSON.stringify(report, null, 2) + '\n';
      process.stdout.write(json);
      if (options.report) await writeFile(options.report, json, { flag: 'wx' });
      if (!options.list && !report.verified) process.exitCode = 1;
    } catch (error) {
      console.error(error.message);
      process.exitCode = 1;
    } finally {
      process.off('SIGINT', cancel);
      process.off('SIGTERM', cancel);
    }
  }
}
