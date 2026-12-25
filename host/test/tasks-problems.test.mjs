import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { EOL, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { setTimeout } from 'node:timers/promises';
import { launch, project } from './helpers.mjs';

async function setup(t, tasks, ...extensions) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'tasks.json'), JSON.stringify({ tasks }));
  const h = await launch(t, p, ...extensions);
  async function start(index = 0, approved = true) {
    h.send({ type: 'task', op: 'pick' });
    h.result(await h.next('pick'), index);
    h.result(await h.next('taskConfirm'), approved);
    if (approved) assert.equal((await h.next('task')).event.op, 'started');
  }
  async function end() {
    for (;;) {
      const { event } = await h.next('task');
      if (event.op === 'ended') return event;
    }
  }
  return { ...p, h, start, end, diagnostics: async () => (await h.next('diagnostics')).items };
}

const task = (label, problemMatcher, script) => ({
  type: 'process', label, command: process.execPath, args: ['-e', script], problemMatcher,
});

test('Custom task matcher follows split ANSI output, handles stderr separately and flushes at exit', async t => {
  const { root, h, start, end, diagnostics } = await setup(t, [
    task('Check', { owner: 'lint', source: 'checker', fileLocation: ['relative', '${workspaceFolder}/lib'],
      pattern: { regexp: '^(.+):(\\d+):(\\d+)-(\\d+):(\\d+): (warning|error) (.+)$',
        file: 1, line: 2, column: 3, endLine: 4, endColumn: 5, severity: 6, message: 7 } },
    `process.stdout.write('a.js:2:4-2:7: \\x1b[31mwar');
     process.stderr.write('ignored\\n');
     setTimeout(() => { process.stdout.write('ning\\x1b[0m broken'); process.exitCode = 4 }, 200)`),
  ]);
  await start();
  assert.equal((await end()).code, 4);
  assert.deepEqual(await diagnostics(), [{ path: join(root, 'lib/a.js'), line: 1, character: 3, endLine: 1,
    endCharacter: 6, severity: 'warn', message: 'broken', owner: 'lint', source: 'checker' }]);
  await h.stop();
});

test('extensions hear of the problems of a task, next to those of their own', async t => {
  const dir = mkdtempSync(join(tmpdir(), 'problems-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ name: 'ear', publisher: 'local', version: '1.0.0', main: './index.js',
    engines: { vscode: '^1.90.0' }, activationEvents: ['*'], contributes: { commands: [{ command: 'ear.tell', title: 'Tell' }] } }));
  writeFileSync(join(dir, 'index.js'), `const v = require('vscode');
exports.activate = () => {
  const heard = [], own = v.languages.createDiagnosticCollection('own');
  v.languages.onDidChangeDiagnostics(e => heard.push(...e.uris.map(uri => uri.path.split('/').pop())));
  v.commands.registerCommand('ear.tell', () => {
    const file = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, 'one.ts');
    own.set(file, [new v.Diagnostic(new v.Range(0, 0, 0, 1), 'Mine')]);
    const rows = v.languages.getDiagnostics(file).map(d => [d.message, d.source, d.severity, d.range.start.line]);
    v.window.showInformationMessage(JSON.stringify([rows, heard.splice(0)]));
  });
};`);
  const { h, start, end } = await setup(t, [
    task('Compile', '$tsc', `const fs = require('node:fs');
      if (!fs.existsSync('ran')) { fs.writeFileSync('ran', ''); console.log('one.ts(3,5): error TS123: First error'); }`),
  ], dir);
  const tell = () => { h.command('ear.tell'); return h.message(); };
  await start();
  await end();
  let [rows, heard] = await tell();
  // Changes are announced a moment later.
  for (let i = 0; i < 40 && !heard.includes('one.ts'); i++) {
    await setTimeout(25);
    [rows, heard] = await tell();
  }
  assert.deepEqual(rows.sort(), [['First error', 'ts', 0, 2], ['Mine', null, 0, 0]]);
  assert.ok(heard.includes('one.ts'));
  await start();
  await end();
  assert.deepEqual((await tell())[0].map(row => row[0]), ['Mine']);
  await h.stop();
});

test('TypeScript and ESLint diagnostics coexist. An approved clean rerun clears only its own findings', async t => {
  const { root, h, start, end, diagnostics } = await setup(t, [
    task('Compile', '$tsc', `const fs = require('node:fs');
      if (!fs.existsSync('ran')) {
        fs.writeFileSync('ran','');
        console.log('one.ts(3,5): error TS123: First error');
        console.log('two.ts:8:7 - error TS234: Second error');
      }`),
    task('Lint', '$eslint-stylish', `console.error(process.cwd() + '/three.js');
      console.error('  7:4  warning  Unexpected code  no-code');
      console.error('  9:8  error  Missing value  value');`),
  ]);
  await start();
  assert.equal((await end()).code, 0);
  const ts = await diagnostics();
  assert.deepEqual(ts.map(i => [i.path, i.line, i.character, i.message, i.severity, i.source]), [
    [join(root, 'one.ts'), 2, 4, 'First error', 'error', 'ts'],
    [join(root, 'two.ts'), 7, 6, 'Second error', 'error', 'ts'],
  ]);
  await start(1);
  await end();
  const both = await diagnostics();
  assert.deepEqual(both.slice(0, 2), ts);
  assert.deepEqual(both.slice(2).map(i => [i.path, i.line, i.character, i.severity, i.source]), [
    [join(root, 'three.js'), 6, 3, 'warn', 'eslint'],
    [join(root, 'three.js'), 8, 7, 'error', 'eslint'],
  ]);
  await start(0, false);
  await start();
  await end();
  assert.deepEqual(await diagnostics(), both.slice(2));
  await h.stop();
});

test('Pathological task regexp is timed out without blocking subsequent tasks', async t => {
  const { h, start, end, diagnostics } = await setup(t, [
    task('Slow', { pattern: { regexp: '^(a+)+$' } }, "console.log('a'.repeat(512)+'b')"),
    task('Healthy', '$gcc', "console.log('hello.c:2:4: warning: unused')"),
  ]);
  await start();
  assert.equal((await end()).code, 0);
  assert.match((await h.next('message')).text, /time budget/);
  await start(1);
  await end();
  assert.equal((await diagnostics())[0].message, 'unused');
  await h.stop();
});

test('Live task results respect openDocuments and leave extension diagnostics intact after cancellation and rerun', async t => {
  const { path, h, start, end, diagnostics } = await setup(t, [
    task('Watch', [{ base: '$eslint-compact', applyTo: 'openDocuments' }], `
      console.log(process.cwd() + '/closed.js: line 1, col 1, Error - hidden (a)');
      const fs = require('node:fs');
      if (!fs.existsSync('ran')) console.log(process.cwd() + '/test.js: line 1, col 2, Warning - live (b)');
      fs.writeFileSync('ran', '');
      setInterval(() => {}, 1000);`),
  ], resolve('test/fixture'));
  h.send({ type: 'document', path, version: 1, languageId: 'javascript', text: 'source', active: true, dirty: false });
  h.command('test.document');
  const extension = await diagnostics();
  assert.equal(extension[0].message, 'Marker');
  await start();
  assert.deepEqual((await diagnostics()).map(d => d.message), ['Marker', 'live']);
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await end()).cancelled, true);
  await start();
  await setTimeout(300);
  h.send({ type: 'task', op: 'stop' });
  await end();
  assert.deepEqual((await diagnostics()).map(d => d.message), ['Marker']);
  await h.stop();
});

test('a standalone tsc watcher clears diagnostics on the next build without stopping on initial errors', async t => {
  const { h, start, end, diagnostics } = await setup(t, [{
    ...task('Watch', '$tsc-watch', `
      console.log('a.ts(4,5): error TS101: first error');
      console.log('[12:00:00] Found 1 error. Watching for file changes.');
      setTimeout(() => {
        console.log('[12:00:01] File change detected. Starting incremental compilation...');
        console.log('[12:00:02] Found 0 errors. Watching for file changes.');
      },450);
      setTimeout(() => process.exit(1),8000);`), isBackground: true,
  }]);
  await start();
  assert.equal((await diagnostics())[0].message, 'first error');
  assert.deepEqual(await diagnostics(), []);
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await end()).cancelled, true);
  await h.stop();
});

test('a named contributed watcher can reference a contributed problem pattern', async t => {
  const p = project(t);
  const fixture = join(p.dir, 'matcher');
  mkdirSync(fixture);
  writeFileSync(join(fixture, 'package.json'), JSON.stringify({
    name: 'checker', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.80.0' },
    contributes: {
      problemPatterns: [{ name: 'line', regexp: '^(.+):(\\d+):(\\d+) (.+)$' }],
      problemMatchers: [{ name: 'checker', pattern: '$line', owner: 'checker', severity: 'warning',
        background: { beginsPattern: '^begin$', endsPattern: '^done$' } }],
    },
  }));
  const { h, start, end, diagnostics } = await setup(t, [{
    ...task('Watch', { base: '$checker' }, "console.log('begin\\ntest.js:1:2 warning\\ndone'); setTimeout(()=>{},8000)"),
    isBackground: true,
  }], fixture);
  await start();
  const [marker] = await diagnostics();
  assert.equal(marker.owner, 'checker');
  assert.equal(marker.source, undefined);
  assert.equal(marker.message, 'test.js:1:2 warning');
  assert.equal(marker.severity, 'warn');
  while (!(await h.next('task')).event.text?.includes('Watching for changes')) {}
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await end()).cancelled, true);
  await h.stop();
});

test('Named multiline task patterns loop with fresh ranges and messages across output batches', async t => {
  const fixture = join(project(t).dir, 'multiline');
  mkdirSync(fixture);
  writeFileSync(join(fixture, 'package.json'), JSON.stringify({
    name: 'multiline', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.80.0' },
    contributes: {
      problemPatterns: [{ name: 'block', patterns: [
        { regexp: '^file (.+): (.+)$', file: 1, message: 2 },
        { regexp: '^([\\d,]+) (warning|error) (.+)$', location: 1, severity: 2, message: 3, loop: true },
      ] }],
      problemMatchers: [{ name: 'lint', pattern: '$block', owner: 'checker' }],
    },
  }));
  const { root, h, start, end, diagnostics } = await setup(t, [
    task('Lint', [{ base: '$lint', source: 'lint' }, '$gcc'], `
      process.stderr.write('2,1 error unrelated\\n');
      process.stdout.write('file a.js: usage\\r');
      setTimeout(() => {
        process.stdout.write('\\n3,4,3,6 warning obsolete\\n6,1 error missing\\n');
        process.stdout.write('file b.js: syntax\\n1,2 warning extra\\n');
        process.stdout.write('demo.c:1:2: note: done');
      }, 250);`),
  ], fixture);
  writeFileSync(join(root, 'demo.c'), '');
  await start();
  assert.equal((await end()).code, 0);
  let items;
  do items = await diagnostics(); while (items.length < 4);
  assert.deepEqual(items.map(d => [d.path, d.source, d.message.replace(EOL, '\n'), d.severity, d.line, d.character, d.endLine, d.endCharacter]), [
    [join(root, 'a.js'), 'lint', 'usage\nobsolete', 'warn', 2, 3, 2, 5],
    [join(root, 'a.js'), 'lint', 'usage\nmissing', 'error', 5, 0, 5, 0],
    [join(root, 'b.js'), 'lint', 'syntax\nextra', 'warn', 0, 1, 0, 1],
    [join(root, 'demo.c'), 'gcc', 'done', 'info', 0, 1, 0, 1],
  ]);
  await h.stop();
});

test('Multiline matchers recover overlapping starts and break at missing or oversized lines', async t => {
  const { root, h, start, end, diagnostics } = await setup(t, [
    task('Parse', [{ pattern: [
      { regexp: '^file (.+)$', file: 1 },
      { regexp: '^(.+)$', message: 1 },
      { regexp: '^line (\\d+)$', line: 1 },
    ] }, { pattern: [
      { regexp: '^check (.+)$', file: 1, kind: 'file' },
      { regexp: '^$' },
      { regexp: '^notice (.+)$', message: 1 },
    ] }], `
      console.log('file ignored\\nbroken\\n\\nline 4');
      console.log('file ignored\\nbroken\\n' + 'x'.repeat(4097) + '\\nline 4');
      console.log('file old\\nfile actual\\nissue\\nline 7');
      console.log('check config\\n\\nnotice malformed');
      console.log('file incomplete\\nmissing last line');`),
  ]);
  await start();
  await end();
  await diagnostics();
  assert.deepEqual((await diagnostics()).map(d => [d.path, d.line, d.message]), [
    [join(root, 'actual'), 6, 'issue'], [join(root, 'config'), 0, 'malformed'],
  ]);
  await h.stop();
});

test('Multiline watcher state is scoped to its build, task and run', async t => {
  const matcher = {
    pattern: [
      { regexp: '^file (.+)$', file: 1, kind: 'file' },
      { regexp: '^issue (.+)$', message: 1, loop: true },
    ],
    background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^done$' },
  };
  const { root, h, start, end, diagnostics } = await setup(t, [{
    ...task('Watch', matcher, `
      const fs = require('node:fs');
      if (fs.existsSync('ran')) {
        console.error('issue stale\\nfile fresh\\nissue clean\\ndone');
      } else {
        fs.writeFileSync('ran', '');
        console.log('begin\\nfile first\\nissue live\\ndone');
        console.error('file old');
        const wait = (file, run) => fs.existsSync(file) ? run() : setTimeout(() => wait(file, run), 20);
        wait('rebuild', () => console.log('begin'));
        wait('problems', () => console.error('issue stale\\nfile next\\nissue second\\nfile dangling'));
        setTimeout(() => process.exit(1), 8000);
      }`), isBackground: true,
  }, task('Other', matcher, "console.error('issue stale\\nfile other\\nissue independent')")]);
  const messages = async () => (await diagnostics()).map(d => d.message);
  await start();
  assert.deepEqual(await messages(), ['live']);
  writeFileSync(join(root, 'rebuild'), '');
  writeFileSync(join(root, 'problems'), '');
  // Older problems stay until the round or the task is done.
  assert.deepEqual(await messages(), ['live', 'stale', 'second']);
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await end()).cancelled, true);
  assert.deepEqual(await messages(), ['stale', 'second']);
  await start(1);
  await end();
  assert.deepEqual(await messages(), ['stale', 'second', 'independent']);
  await start();
  await end();
  assert.deepEqual(await messages(), ['clean', 'independent']);
  await h.stop();
});

test('A multiline watcher says what is wrong with its loops, and errors block its dependent task', async t => {
  const watcher = (label, loop) => ({
    ...task(label, {
      pattern: [
        { regexp: '^file (.+)$', file: 1, loop },
        { regexp: '^([0-9]+) (.+)$', line: 1, message: 2, loop: true },
      ],
      background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^ready$' },
    }, "console.log('file app.js\\n5 missing\\nready'); setTimeout(() => {}, 8000)"),
    isBackground: true,
  });
  const { h, end, diagnostics } = await setup(t, [
    watcher('Invalid', true), watcher('Compile', false),
    { ...task('Run', [], 'process.exit(7)'), dependsOn: 'Compile' },
  ]);
  h.send({ type: 'task', op: 'pick' });
  h.result(await h.next('pick'), 2);
  assert.match((await h.next('message')).text, /The loop property is only supported on the last line matcher/);
  for (const name of ['Compile', 'Run']) {
    const request = await h.next('taskConfirm');
    assert.equal(request.name, name);
    h.result(request, true);
  }
  assert.match((await end()).error, /Compile failed.*problem matcher/);
  assert.equal((await diagnostics())[0].message, 'missing');
  await h.stop();
});
