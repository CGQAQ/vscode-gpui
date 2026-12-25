import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const task = (label, problemMatcher, lines) => ({
  type: 'process', label, command: process.execPath, args: ['-e', `console.log(${JSON.stringify(lines.join('\n'))})`], problemMatcher,
});

async function setup(t, tasks, ...extensions) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ version: '2.0.0', tasks }));
  for (const name of ['a.c', 'b.c', 'other.js']) writeFileSync(join(p.root, name), '');
  const h = await launch(t, p, ...extensions);
  /** Runs a task to its end. */
  async function run(index = 0) {
    h.send({ type: 'task', op: 'pick' });
    h.result(await h.next('pick'), index);
    h.result(await h.next('taskConfirm'), true);
    while ((await h.next('task')).event.op !== 'ended');
  }
  /** The problems as soon as there are some that fit. */
  async function problems(fits = items => items.length) {
    for (;;) {
      const { items } = await h.next('diagnostics');
      if (fits(items)) return items.map(d => [d.path.slice(p.root.length + 1).replaceAll('\\', '/'), d.line + 1, d.character + 1, d.severity, d.message, d.code?.value ?? d.code, d.owner]);
    }
  }
  return { ...p, h, run, problems };
}

test('all matchers of VS Code are there by name', async t => {
  const { h, run, problems, root } = await setup(t, [
    task('all', ['$msCompile', '$go', '$jshint', '$lessCompile'], [
      `${process.platform === 'win32' ? 'C:\\outside\\a.cs' : '/outside/a.cs'}(7,3): error CS1002: ; expected`,
      'main.go:4:2: undefined: x',
    ]),
  ]);
  await run();
  const items = await problems(items => items.length === 2);
  assert.deepEqual(items.map(item => item.slice(1)).sort(), [
    [4, 2, 'error', 'undefined: x', undefined, 'go'],
    [7, 3, 'error', '; expected', 'CS1002', 'msCompile'],
  ]);
  assert.ok(root);
  await h.stop();
});

test('a wrong matcher is named, and the task runs with the others', async t => {
  const { h, run, problems } = await setup(t, [task('check', ['$nobody', { pattern: { regexp: '(', message: 1 } }, '$gcc'], ['a.c:1:2: error: broken'])]);
  await run();
  const texts = [];
  while (texts.length < 3) texts.push((await h.next('message')).text);
  assert.match(texts[0], /The string \( is not a valid regular expression/);
  assert.equal(texts[2], 'There are issues with task "check". See the output for more details.');
  assert.deepEqual(await problems(), [['a.c', 1, 2, 'error', 'broken', undefined, 'cpptools']]);
  await h.stop();
});

/** An extension that checks files itself until they are closed. */
function checker(t) {
  const dir = mkdtempSync(join(tmpdir(), 'owner-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ name: 'own', publisher: 'local', version: '1.0.0', main: './index.js',
    engines: { vscode: '^1.90.0' }, activationEvents: ['*'], contributes: { commands: [{ command: 'own.set', title: 'Set' }] } }));
  writeFileSync(join(dir, 'index.js'), `const v = require('vscode');
exports.activate = () => {
  const own = v.languages.createDiagnosticCollection('checker');
  v.workspace.onDidCloseTextDocument(document => own.delete(document.uri));
  v.commands.registerCommand('own.set', (...names) => {
    for (const name of names) own.set(v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name), [new v.Diagnostic(new v.Range(0, 0, 0, 1), 'Mine')]);
    v.window.showInformationMessage('"set"');
  });
};`);
  return dir;
}

test('a task with the owner of an extension takes over the files that it reports', async t => {
  const { h, run, problems } = await setup(t, [task('check', { base: '$gcc', owner: 'checker' }, ['a.c:1:2: error: broken'])], checker(t));
  h.send({ type: 'command', id: 'own.set', args: ['a.c', 'b.c'] });
  assert.equal(await h.message(), 'set');
  assert.equal((await problems(items => items.length === 2)).length, 2);
  await run();
  const items = await problems(items => items.some(item => item.message === 'broken'));
  assert.deepEqual(items.map(([path, , , , message]) => [path, message]).sort(), [['a.c', 'broken'], ['b.c', 'Mine']]);
  await h.stop();
});

test('what a compiler says about closed files shows once the editor closes', async t => {
  const watch = task('watch', { base: '$gcc', applyTo: 'closedDocuments', background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^done$' } },
    ['begin', 'test.js:1:2: error: broken', 'other.js:1:2: error: other', 'done']);
  watch.args[1] += '; setTimeout(() => {}, 9000)';
  const { h, path, problems } = await setup(t, [{ ...watch, isBackground: true }], checker(t));
  h.send({ type: 'document', path, version: 1, languageId: 'javascript', text: '', active: true, dirty: false });
  h.send({ type: 'command', id: 'own.set', args: ['test.js'] });
  assert.equal(await h.message(), 'set');
  h.send({ type: 'task', op: 'pick' });
  h.result(await h.next('pick'), 0);
  h.result(await h.next('taskConfirm'), true);
  const names = items => items.map(item => item[0] + ' ' + item[4]).sort();
  assert.deepEqual(names(await problems(items => items.length === 2)), ['other.js other', 'test.js Mine']);
  h.send({ type: 'close', path });
  assert.deepEqual(names(await problems(items => items.length === 2)), ['other.js other', 'test.js broken']);
  h.send({ type: 'task', op: 'stop' });
  await h.stop();
});
