import assert from 'node:assert/strict';
import { existsSync, mkdirSync, renameSync, symlinkSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const task = (fileLocation, script, extras) => ({
  type: 'process', label: 'Check', command: process.execPath, args: ['-e', script],
  problemMatcher: { base: '$gcc', fileLocation, ...extras },
});
const put = (path, text = '') => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
  return path;
};

async function fixture(t, tasks, folders = false) {
  const p = project(t);
  const library = join(p.dir, 'shared lib');
  put(join(p.root, '.vscode', 'tasks.json'), JSON.stringify({ tasks }));
  if (folders) {
    mkdirSync(library);
    p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([
      { name: 'App', path: p.root }, { name: 'Library', path: library },
    ]) };
  }
  const h = await launch(t, p);
  async function choose(index = 0) {
    h.send({ type: 'task', op: 'pick' });
    h.result(await h.next('pick'), index);
  }
  async function start(index = 0) {
    await choose(index);
    h.result(await h.next('taskConfirm'), true);
    let event;
    // Warnings go to the log of the tasks as well.
    do ({ event } = await h.next('task')); while (event.op === 'log');
    assert.equal(event.op, 'started');
  }
  async function finish() {
    for (;;) {
      const { event } = await h.next('task');
      if (event.op === 'ended') return event;
    }
  }
  return { ...p, h, choose, start, finish, library, items: async () => (await h.next('diagnostics')).items };
}

test('Search matcher maps short names, path components and Windows separators, keeping unmatched errors', async t => {
  const { root, start, finish, items, h } = await fixture(t, [
    task('search', String.raw`
      console.log('a.c:2:8: warning: short');
      console.log('module/b.c:3:1: error: suffix');
      console.log('lib\\c.c:1:1: warning: backslash');
      console.log('missing.c:1:3: error: fallback');
      console.log('local.c:4:3: warning: nearest');
      console.log(process.cwd() + '/absolute.c:1:1: warning: absolute');`),
  ]);
  put(join(root, 'data.c'));
  put(join(root, 'notmodule', 'b.c'));
  put(join(root, 'sub', 'local.c'));
  const files = ['sub/a.c', 'src/module/b.c', 'src/lib/c.c', 'local.c'].map(path => put(join(root, path)));
  await start();
  assert.equal((await finish()).code, 0);
  const result = await items();
  assert.deepEqual(result.map(i => i.path), [...files.slice(0, 3), join(root, 'missing.c'), files[3], join(root, 'absolute.c')]);
  assert.equal(result[0].character, 7);
  assert.equal(result[0].severity, 'warn');
  await h.stop();
});

test('Named search roots respect include order, exclude subtrees and filter on the resolved document', async t => {
  const { root, start, finish, items, library, h } = await fixture(t, [
    task(['search', { include: ['${workspaceFolder:Library}/src', '${cwd}'], exclude: '${workspaceFolder:Library}/src/build' }],
      "console.log('common.c:1:1: warning: chosen');console.log('hidden.c:1:1: warning: not open')", { applyTo: 'openDocuments' }),
  ], true);
  put(join(root, 'common.c'));
  put(join(library, 'src', 'build', 'sub', 'common.c'));
  put(join(library, 'src', 'impl', 'hidden.c'));
  const selected = put(join(library, 'src', 'impl', 'common.c'));
  h.send({ type: 'document', path: selected, version: 1, languageId: 'c', text: '', active: true, dirty: false });
  await start();
  assert.equal((await finish()).code, 0);
  assert.deepEqual((await items()).map(i => i.path), [selected]);
  await h.stop();
});

test('Search ignores directory links, including a linked include ancestor, and reports invalid roots', async t => {
  const { root, dir, h, start, finish, items } = await fixture(t, [
    task(['search', { include: ['alias/src', '.'] }], "console.log('file.c:1:1: warning: issue')"),
    { ...task(['search', { include: '..' }], ''), label: 'Wrong scope' },
  ]);
  put(join(dir, 'outside', 'src', 'file.c'));
  symlinkSync(join(dir, 'outside'), join(root, 'alias'), process.platform === 'win32' ? 'junction' : 'dir');
  const inside = put(join(root, 'wanted', 'file.c'));
  await start();
  assert.equal((await finish()).code, 0);
  assert.equal((await items())[0].path, inside);
  await start(1);
  assert.match((await h.next('message')).text, /inside the workspace/);
  await finish();
  await h.stop();
});

const watcher = { background: { activeOnStart: true, beginsPattern: '^begin$', endsPattern: '^ready$' } };
test('Search snapshots refresh on watcher cycles and are first built after task approval', async t => {
  const watch = task(['search', { include: 'build' }], `
    console.log('input.c:1:1: warning: one\\nready');
    const fs = require('node:fs');
    const timer = setInterval(() => {
      if (fs.existsSync('again')) {
        clearInterval(timer);
        console.log('begin\\ninput.c:1:1: warning: two\\nready');
      }
    }, 40);
    setTimeout(() => process.exit(1), 8000);`, watcher);
  const { root, h, choose, items, finish } = await fixture(t, [{ ...watch, isBackground: true }]);
  await choose();
  const review = await h.next('taskConfirm');
  const before = put(join(root, 'build', 'first', 'input.c'));
  h.result(review, true);
  assert.equal((await items())[0].path, before);
  const after = join(root, 'build', 'input.c');
  renameSync(before, after);
  put(join(root, 'again'));
  // The file that is gone has no problems anymore.
  assert.deepEqual((await items()).map(item => item.path), [after]);
  h.send({ type: 'task', op: 'stop' });
  assert.equal((await finish()).cancelled, true);
  await h.stop();
});

test('Watch readiness waits for async search before allowing a dependent task', async t => {
  const watch = task('search', `
    console.log('file.c:1:1: error: broken');
    console.log('log\\n'.repeat(800));
    console.log('ready');
    setTimeout(() => process.exit(1), 8000);`, watcher);
  const { root, h, choose, finish, items } = await fixture(t, [
    { ...watch, isBackground: true },
    { ...task('relative', "require('node:fs').writeFileSync('ran','')"), label: 'Build', dependsOn: 'Check' },
  ]);
  const source = put(join(root, 'src', 'file.c'));
  await choose(1);
  for (const label of ['Check', 'Build']) {
    const review = await h.next('taskConfirm');
    assert.equal(review.name, label);
    h.result(review, true);
  }
  assert.match((await finish()).error, /Errors reported by a problem matcher/);
  assert.equal((await items())[0].path, source);
  assert.equal(existsSync(join(root, 'ran')), false);
  await h.stop();
});

test('Invalid search options on a watcher show before approval', async t => {
  const malformed = task(['search', { include: Array(33).fill('src') }], '', watcher);
  const { h, choose } = await fixture(t, [{ ...malformed, isBackground: true }]);
  await choose();
  assert.match((await h.next('message')).text, /up to 32 directories/);
  h.result(await h.next('taskConfirm'), false);
  await h.stop();
});
