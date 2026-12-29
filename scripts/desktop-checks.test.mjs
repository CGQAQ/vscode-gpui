// No native windows or network connections. Only the catalog test reads Rust
// source. Runner tests launch small local Node children outside the desktop CLI.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { coverage, evaluate, execute, isolated, parse, totals } from './desktop-checks.mjs';
import { probes, selection } from './desktop-probes.mjs';

const script = join(import.meta.dirname, 'desktop-checks.mjs');
const cli = (...args) => spawnSync(process.execPath, [script, ...args],
  { encoding: 'utf8', timeout: 10000, windowsHide: true });

test('every probe uses its Rust flag, exact output line and stream', () => {
  const root = resolve(import.meta.dirname, '../src/workbench');
  const rust = path => readFileSync(join(root, path), 'utf8');
  const dispatcher = rust('smoke.rs') + rust('../main.rs');
  // Require a distinct workflow for every native flag, even when it is
  // dispatched from its own module instead of smoke.rs.
  const flags = new Set();
  const src = resolve(root, '..');
  for (const file of readdirSync(src, { recursive: true })) {
    if (!file.endsWith('.rs')) continue;
    const text = readFileSync(join(src, file), 'utf8');
    for (const [, flag] of text.matchAll(/"(CODE_GPUI_[A-Z0-9_]+_PROBE)"/g)) flags.add(flag);
  }
  assert.deepEqual(new Set(probes.map(p => p.flag)), flags);
  assert.equal(new Set(probes.map(p => p.area)).size, 10);
  for (const key of ['id', 'flag', 'marker']) assert.equal(new Set(probes.map(p => p[key])).size, probes.length);
  for (const p of probes) {
    const source = rust(p.source);
    assert.ok((source + dispatcher).includes('"' + p.flag + '"'), p.flag);
    const language = { TEXTMATE: 'quartz', BUILTIN_INJECTIONS: 'javascript' }[p.id];
    if (language) assert.ok(source.includes('"' + language + '"'));
    const matches = [...source.matchAll(/\b(e?println)!\(\s*"([^"]+)"\s*,?\s*\)/g)]
      .filter(([, , line]) => line.replace('{language}', language) === p.marker);
    assert.equal(matches.length, 1, p.id);
    assert.equal(matches[0][1], p.stream === 'stderr' ? 'eprintln' : 'println', p.id);
  }
});

test('selection is exact, ordered and deduplicated, with only documented platform skips', () => {
  const { areas, ids } = parse(['--area', 'editor,git', '--area', 'git']);
  const selected = selection('darwin', areas, ids);
  assert.deepEqual(selected.map(c => c.id),
    probes.filter(p => p.area === 'editor' || p.area === 'git').map(p => p.id));
  assert.ok(selected.some(c => c.id === 'GIT_MERGE'));
  assert.ok(selected.some(c => c.id === 'EDITOR_NAVIGATION'));
  assert.ok(selected.every(c => areas.includes(c.area)));
  assert.deepEqual(selection('win32').filter(c => c.skip).map(c => c.id).sort(), ['SHELL', 'TERMINAL_FIXES']);
  assert.ok(selection('win32', [], ['DEBUG_TERMINAL'])[0].limitation);
  const skipped = platform => selection(platform).filter(c => c.skip).map(c => c.id);
  assert.deepEqual(skipped('darwin').sort(), ['BROWSER_DEVICE', 'BROWSER_RESTART', 'BROWSER_SITE', 'BROWSER_TAB', 'DRAWN_PAGES']);
  assert.ok(['BROWSER', 'BROWSER_TAB', 'PAGE_SEARCH'].every(id => skipped('linux').includes(id)));
  assert.ok(['DRAWN_PAGES', 'MARKDOWN_PREVIEW', 'PDF', 'SHELL'].every(id => !skipped('linux').includes(id)));
  assert.throws(() => selection('darwin', ['git'], ['GIT_PARTIAL']));
  assert.throws(() => parse(['--timeout-ms', 'NaN']));
  assert.equal(parse([]).jobs, 1);
  assert.equal(parse(['--jobs', '6']).jobs, 6);
  for (const jobs of ['0', '17', '2.5', 'all']) assert.throws(() => parse(['--jobs', jobs]), /1–16/);
  for (const args of [['--area', 'gitt'], ['--probe', 'GIT_NOT_A_PROBE'], ['--probe', 'WAIT,'], ['--fake']]) {
    assert.equal(cli('--list', ...args).status, 1);
  }
});

test('an exit code, common setup, partial line, wrong stream or different marker cannot pass', () => {
  const [first, second] = probes;
  const ok = { code: 0, signal: null, stdout: first.marker + '\r\n', stderr: '' };
  assert.equal(evaluate(first, ok), undefined);
  for (const delta of [
    { code: 1 }, { signal: 'SIGKILL' }, { reason: 'timeout' }, { stderr: 'thread panicked at test' },
    { stdout: '' }, { stdout: 'Verified shared and independent drafts, split selections, pins, recent editors and external change protection.' },
    { stdout: 'prefix ' + first.marker }, { stdout: first.marker + ' extra' },
    { stdout: second.marker }, { stdout: '', stderr: first.marker },
    { stdout: ok.stdout + first.marker }, { stdout: ok.stdout + second.marker },
  ]) assert.ok(evaluate(first, { ...ok, ...delta }));
  const stderr = probes.find(c => c.id === 'ROUTING');
  assert.equal(evaluate(stderr, { ...ok, stdout: '', stderr: stderr.marker + '\n' }), undefined);
});

test('a headless plan never launches a binary or reports verification, reports are not overwritten', t => {
  const dir = mkdtempSync(join(tmpdir(), 'gpui-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const out = join(dir, 'results.json');
  const result = cli('--list', '--binary', 'missing', '--probe', 'GIT_MERGE', '--report', out);
  assert.equal(result.status, 0, result.stderr);
  const report = JSON.parse(result.stdout);
  assert.equal(report.mode, 'plan');
  assert.equal(report.desktopRuns, 0);
  assert.equal(report.verified, false);
  assert.equal(report.unrun, 1);
  assert.equal(report.platform, process.platform);
  assert.equal(cli('--list', '--report', out).status, 1);
  assert.deepEqual(JSON.parse(readFileSync(out, 'utf8')), report);
  assert.equal(totals('fixture', [{ status: 'passed', launched: true }]).verified, false);
  assert.equal(totals('desktop', [{ status: 'skipped' }]).verified, false);
  assert.equal(totals('desktop', [{ status: 'passed' }]).verified, false);
  assert.equal(totals('desktop', [{ status: 'passed', launched: true }, { status: 'unrun' }]).verified, false);
});

test('only a complete run can claim full coverage, and skipped workflows stay visible by area', () => {
  const pass = row => ({ ...row, launched: true, status: 'passed' });
  const simulate = platform => selection(platform).map(row => row.skip ? row : pass(row));
  // Each system skips some, so pretend.
  const all = selection('darwin').map(pass);
  assert.equal(coverage('desktop', simulate('darwin')).complete, false);
  const full = coverage('desktop', all);
  assert.ok(full.complete);
  assert.equal(Object.keys(full.areas).length, 10);
  assert.equal(Object.values(full.areas).reduce((n, a) => n + a.passed, 0), probes.length);
  assert.equal(coverage('plan', all).complete, false);
  assert.equal(coverage('desktop', all.slice(1)).complete, false);
  assert.equal(coverage('desktop', [...all.slice(1), all[1]]).complete, false);
  const limited = coverage('desktop', simulate('win32'));
  assert.equal(limited.complete, false);
  assert.equal(limited.areas.terminals.skipped, 2);
  assert.equal(limited.areas.terminals.passed, limited.areas.terminals.available - 2);
  all[0].status = 'failed';
  assert.equal(coverage('desktop', all).complete, false);
});

test('a version mismatch stops before launching the first native probe', () => {
  const result = cli('--binary', process.execPath, '--area', 'languages');
  assert.equal(result.status, 1);
  const report = JSON.parse(result.stdout);
  assert.equal(report.desktopRuns, 0);
  assert.equal(report.passed, 0);
  assert.equal(report.unrun, report.selected);
  assert.ok(report.error);
});

test('each child receives only its requested probe in a fresh disposable profile', async () => {
  const child = [
    'const fs = require("node:fs"), os = require("node:os"), env = process.env;',
    'const paths = [process.cwd(), env.CODE_GPUI_DATA_DIR, os.homedir(), os.tmpdir()];',
    'for (const path of paths.slice(1)) fs.writeFileSync(path + "/state", "disposable");',
    'console.log(JSON.stringify({ paths, probes: Object.keys(env).filter(k => k.endsWith("_PROBE")) }));',
  ].join('\n');
  const dirs = new Set();
  for (const { flag } of probes.slice(0, 2)) {
    const output = await isolated(process.execPath, ['-e', child], { timeoutMs: 10000, flag });
    assert.equal(output.code, 0, output.stderr);
    const { paths, probes } = JSON.parse(output.stdout);
    assert.deepEqual(probes, [flag]);
    assert.equal(new Set(paths).size, 4);
    assert.ok(paths.every(p => !existsSync(p)));
    dirs.add(paths[0]);
  }
  assert.equal(dirs.size, 2);
});

test('pictures of a workflow stay if somebody wants them', async () => {
  const kept = mkdtempSync(join(tmpdir(), 'gpui-pictures-'));
  try {
    const draw = 'fs.mkdirSync("target/smoke",{recursive:true});fs.writeFileSync("target/smoke/a.png","picture");process.exit(1)';
    const pictures = join(kept, 'WORKBENCH');
    await isolated(process.execPath, ['-e', draw], { timeoutMs: 10000, pictures });
    assert.equal(readFileSync(join(pictures, 'a.png'), 'utf8'), 'picture');
    // One that draws nothing is fine, too.
    const none = join(kept, 'SHELL');
    assert.equal((await isolated(process.execPath, ['-e', ''], { timeoutMs: 10000, pictures: none })).code, 0);
    assert.ok(!existsSync(none));
  } finally {
    rmSync(kept, { recursive: true });
  }
  assert.equal(parse(['--pictures', 'here']).pictures, resolve('here'));
});

test('timeouts terminate a stuck child and remove its working directory', async () => {
  const result = await isolated(process.execPath, ['-e', 'console.log(process.cwd());setInterval(()=>{},1000)'],
    { timeoutMs: 1500 });
  assert.equal(result.reason, 'timeout');
  assert.ok(result.stdout.trim());
  assert.ok(!existsSync(result.stdout.trim()));
});

test('fixture runs are serial, collect failures and skip only the specified cases', async () => {
  const cases = selection('win32', [], ['SHELL', 'TEXTMATE', 'DEBUG_SOURCE', 'GIT_MERGE']);
  const done = [];
  let active = false;
  await execute(cases, async row => {
    assert.equal(active, false);
    active = true;
    const code = row.id === 'DEBUG_SOURCE' ? 'console.log("different check")' : 'console.log(process.argv[1])';
    const result = await isolated(process.execPath, ['-e', code, row.marker], { timeoutMs: 10000, flag: row.flag });
    active = false;
    return result;
  }, row => done.push([row.id, row.status]));
  assert.deepEqual(done, [['GIT_MERGE', 'passed'], ['DEBUG_SOURCE', 'failed'], ['TEXTMATE', 'passed']]);
  assert.equal(totals('fixture', cases).desktopRuns, 0);
  assert.equal(totals('fixture', cases).verified, false);
});

test('several workflows run at a time, and one that cannot go on ends the run', async () => {
  const cases = () => selection('win32', [], ['TEXTMATE', 'DEBUG_SOURCE', 'GIT_MERGE', 'WORKBENCH']);
  let active = 0;
  let most = 0;
  const invoke = async row => {
    most = Math.max(most, ++active);
    await new Promise(done => setTimeout(done, 20));
    active -= 1;
    return { stdout: row.marker, stderr: '', code: 0, signal: null };
  };
  const rows = cases();
  const done = [];
  await execute(rows, invoke, row => done.push(row.id), 3);
  assert.equal(most, 3);
  assert.deepEqual(done.sort(), rows.map(row => row.id).sort());
  assert.ok(rows.every(row => row.status === 'passed' && row.launched));

  const stopped = cases();
  const [first] = stopped;
  await assert.rejects(execute(stopped, async row => {
    if (row === first) throw new Error('No start');
    return invoke(row);
  }, undefined, 2), /No start/);
  assert.equal(active, 0);
  assert.deepEqual(stopped.map(row => row.status), ['pending', 'passed', 'pending', 'pending']);
});

test('a workflow that fails next to others runs again by itself', async () => {
  const cases = () => selection('win32', [], ['TEXTMATE', 'DEBUG_SOURCE', 'GIT_MERGE']);
  let active = 0;
  const invoke = async row => {
    const alone = ++active === 1;
    await new Promise(done => setTimeout(done, 20));
    active -= 1;
    const works = row.id === 'TEXTMATE' || row.id === 'DEBUG_SOURCE' && alone;
    return { stdout: works ? row.marker : 'step ' + row.id, stderr: '', code: 0, signal: null };
  };
  const rows = cases();
  await execute(rows, invoke, undefined, 3);
  const said = Object.fromEntries(rows.map(row => [row.id, [row.firstOutput, row.output]]));
  assert.deepEqual(said, { GIT_MERGE: [['step GIT_MERGE'], ['step GIT_MERGE']], DEBUG_SOURCE: [['step DEBUG_SOURCE'], undefined], TEXTMATE: [undefined, undefined] });
  const states = Object.fromEntries(rows.map(row => [row.id, [row.status, !!row.firstError]]));
  assert.deepEqual(states, { GIT_MERGE: ['failed', true], DEBUG_SOURCE: ['passed', true], TEXTMATE: ['passed', false] });
  assert.equal(totals('desktop', rows).repeated, 2);
  assert.equal(totals('desktop', rows).verified, false);

  const single = cases();
  await execute(single, invoke);
  assert.equal(totals('desktop', single).repeated, 0);
});

test('interruption cancels the active process and subsequent launches', async () => {
  const controller = new AbortController();
  const opts = { timeoutMs: 10000, signal: controller.signal };
  const run = isolated(process.execPath, ['-e', 'console.log(process.cwd());setInterval(()=>{},1000)'], opts);
  const timer = setTimeout(() => controller.abort(), 1000);
  try {
    const result = await run;
    assert.equal(result.reason, 'interrupted');
    assert.ok(result.stdout.trim());
    assert.ok(!existsSync(result.stdout.trim()));
    await assert.rejects(isolated(process.execPath, ['--version'], opts), { name: 'AbortError' });
  } finally {
    clearTimeout(timer);
  }
});
