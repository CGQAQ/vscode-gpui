// Measures the app with a smoke build. The best of several runs counts,
// because other programs can only make a run slower.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
const usage = `node scripts/speed.mjs [--runs 3] [--only start,empty,small,middle,large,huge,folder,churn,hosted,terminals,pages] [--binary FILE]
    [--alone] [--samples NAME] [--save FILE.json] [--against FILE.json]
Build with cargo build --release --features smoke and build host/dist first.
--alone runs without extensions. --against compares with the numbers of --save.
--samples shows where the time goes, for names such as middle.type. It is for Windows
on x64, not for start, and needs a build with CARGO_PROFILE_RELEASE_DEBUG=line-tables-only.`;

const options = { runs: 3, binary: join(target, 'release', process.platform === 'win32' ? 'code-gpui.exe' : 'code-gpui') };
const args = process.argv.slice(2);
while (args.length) {
  const name = args.shift().replace(/^--/, '');
  if (name === 'alone') options.alone = true;
  else if (['runs', 'only', 'binary', 'samples', 'save', 'against'].includes(name) && args.length) options[name] = args.shift();
  else {
    console.log(usage);
    process.exit(name === 'help' ? 0 : 1);
  }
}

options.binary = resolve(options.binary);
const dir = join(target, 'speed');
const files = join(dir, 'files');
mkdirSync(files, { recursive: true });
const best = {};
const note = text => {
  for (const [, name, value] of text.matchAll(/^speed (\S+) ([\d.]+)$/gm)) {
    best[name] = Math.min(best[name] ?? Infinity, Number(value));
  }
};
// Opens a folder with a file as a user does, until the extensions run and for
// `more` milliseconds. The window stays hidden.
function start(env, cwd, more) {
  const folder = join(files, 'start'), file = join(folder, 'main.ts');
  mkdirSync(folder, { recursive: true });
  writeFileSync(file, 'export const answer = 42;\n');
  return new Promise((done, failed) => {
    const child = spawn(options.binary, ['--new-window', folder, file], { cwd, env: { ...env, CODE_GPUI_SPEED_START: '1' } });
    let out = '';
    const late = setTimeout(() => child.kill(), 60_000);
    child.stdout.setEncoding('utf8').on('data', text => {
      out += text;
      if (/^speed start.host\/ready .*\n/m.test(out)) setTimeout(() => child.kill(), more);
    });
    child.stderr.setEncoding('utf8').on('data', text => { out += text; });
    child.on('error', failed).on('exit', () => {
      clearTimeout(late);
      done(out);
    });
  });
}

for (let run = 0; run < Number(options.runs); run++) {
  const own = join(dir, 'run');
  // The extension host of the last run ends a little after its window.
  // What a workflow keeps for its folder is beside that folder.
  for (const old of [own, join(dir, 'smoke-state')]) rmSync(old, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  for (const name of ['data', 'temp']) mkdirSync(join(own, name), { recursive: true });
  const env = {
    ...process.env, CODE_GPUI_SPEED_DIR: files, CODE_GPUI_NODE: process.execPath,
    CODE_GPUI_DATA_DIR: join(own, 'data'), TMP: join(own, 'temp'), TEMP: join(own, 'temp'), TMPDIR: join(own, 'temp'),
  };
  if (options.samples) Object.assign(env, { CODE_GPUI_SPEED_SAMPLES: options.samples, _NT_SYMBOL_PATH: dirname(options.binary) });
  if (!options.only || options.only.split(',').includes('start')) {
    // The extension host keeps its compiled code 10 seconds after a start, so
    // the next one is faster.
    note(await start(env, own, 11_000));
    note((await start(env, own, 0)).replaceAll('speed start.', 'speed again.'));
    if (options.only === 'start') continue;
  }
  if (options.only) env.CODE_GPUI_SPEED_ONLY = options.only;
  if (options.alone) env.CODE_GPUI_SPEED_ALONE = '1';
  env.CODE_GPUI_SPEED_RUN = '1';
  const done = spawnSync(options.binary, ['--smoke-test'], { env, cwd: own, encoding: 'utf8', maxBuffer: 1 << 28, timeout: 320_000 });
  if (done.error) throw done.error;
  if (done.status !== 0) {
    console.error(done.stdout, done.stderr);
    throw new Error(`The app ended with ${done.status ?? done.signal}`);
  }
  if (options.samples) console.log(done.stdout.slice(Math.max(0, done.stdout.indexOf('== '))));
  note(done.stdout);
}
const before = options.against ? JSON.parse(readFileSync(options.against, 'utf8')) : {};
for (const [name, value] of Object.entries(best)) {
  const old = before[name];
  console.log(name.padEnd(28), value.toFixed(2).padStart(10), old === undefined ? '' : old.toFixed(2).padStart(10));
}
if (options.save) writeFileSync(options.save, JSON.stringify(best, null, 2) + '\n');
