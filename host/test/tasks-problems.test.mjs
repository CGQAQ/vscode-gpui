import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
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
    endCharacter: 6, severity: 'warn', message: 'broken', source: 'checker' }]);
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
      console.log('closed.js: line 1, col 1, Error - hidden');
      console.log('test.js: line 1, col 2, Warning - live');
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
  assert.deepEqual(await diagnostics(), extension);
  h.send({ type: 'task', op: 'stop' });
  await end();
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
  assert.equal(marker.source, 'checker');
  assert.equal(marker.message, 'warning');
  assert.equal(marker.severity, 'warn');
  while (!(await h.next('task')).event.text?.includes('Watching for changes')) {}
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await end()).cancelled, true);
  await h.stop();
});
