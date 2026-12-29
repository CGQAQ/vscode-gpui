import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { fileUri, fsPath, launch, project } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const h = await launch(t, p, 'test/inset-fixture');
  const left = { kind: 'text', path: p.path, id: 'left', title: 'test.js' };
  const right = { ...left, id: 'right' };
  const tabs = split => h.send({ type: 'tabs', tabs: [left, right], active: 0, groups: split
    ? [{ id: 1, indices: [0], active: 0 }, { id: 2, indices: [1], active: 1 }]
    : [{ id: 1, indices: [0, 1], active: 0 }] });
  h.send({ type: 'document', path: p.path, version: 1, languageId: 'javascript',
    text: 'one\ntwo\nthree', active: true, dirty: false, tabId: 'left' });
  tabs(true);
  const run = (name, ...args) => h.send({ type: 'command', id: 'test.inset.' + name, args });
  const event = ({ handle, generation }, event, message) => h.send({ type: 'editorInset', handle, generation, event, message });
  const next = () => h.next('editorInset');
  return { h, p, tabs, run, event, next };
}

test('editor inset routes HTML, local assets and replies to the exact pane of a shared model', async t => {
  const { h, p, tabs, run, event, next } = await fixture(t);
  run('create', 2, 0, 3);
  const open = await next();
  assert.deepEqual([open.op, open.handle, open.tabId, open.path, open.line, open.height], ['open', 0, 'right', p.path, 0, 3]);
  assert.equal(open.enableScripts, true);
  assert.deepEqual(open.roots, [p.root, fsPath(resolve('test/inset-fixture'))]);
  assert.match(open.html, /Editor inset on line 1/);
  assert.ok(open.html.includes(process.platform !== 'darwin' ? 'https://vscode-resource.local/' : 'vscode-resource://local/'));
  event(open, 'message', 'ready');
  const post = await next();
  assert.deepEqual([post.op, post.handle, post.message], ['post', open.handle, { greeting: 'hello' }]);
  h.result(post, true);
  assert.equal((await h.next('channelAppend')).text.trim(), 'delivered true');
  run('html', '<b>Changed</b>');
  const update = await next();
  assert.deepEqual(update, { ...open, html: '<b>Changed</b>' });
  tabs(false);
  assert.deepEqual(await next(), { type: 'editorInset', op: 'dispose', handle: 0 });
  event(open, 'message', 'ready');
  run('count');
  assert.equal(await h.message(), 1);
  assert.ok(!h.pendingTypes().includes('editorInset'));
  await h.stop();
});

test('inset options revoke scripts, cancel pending posts and fence late native callbacks', async t => {
  const { h, run, next, event } = await fixture(t);
  run('create');
  const open = await next();
  run('post', 'pending');
  const pending = await next();
  run('options', false);
  const disabled = await next();
  assert.equal(disabled.enableScripts, false);
  assert.deepEqual(disabled.roots, []);
  assert.equal(disabled.generation, 2);
  assert.equal(await h.message(), false);
  h.result(pending, true);
  run('post', 'blocked');
  assert.equal(await h.message(), false);
  event(disabled, 'message', 'ready');
  run('options', true);
  const active = await next();
  assert.equal(active.generation, 3);
  event(open, 'dispose');
  event(open, 'message', 'ready');
  run('count');
  assert.equal(await h.message(), 0);
  run('post', 'disposed');
  assert.equal((await next()).generation, 3);
  event(active, 'dispose');
  assert.equal(await h.message(), false);
  run('dispose');
  run('count');
  assert.equal(await h.message(), 1);
  assert.ok(!h.pendingTypes().includes('editorInset'));
  await h.stop();
});

test('invalid inset dimensions dispose once without allocating a native view', async t => {
  const { h, run } = await fixture(t);
  run('create', 1, -1, 4);
  assert.equal((await h.next('channelAppend')).text.trim(), 'disposed');
  run('create', 1, 0, 0);
  assert.equal((await h.next('channelAppend')).text.trim(), 'disposed');
  run('count');
  assert.equal(await h.message(), 2);
  assert.ok(!h.pendingTypes().includes('editorInset'));
  await h.stop();
});

test('comparison insets use the exact modified tab and expire on refresh without accepting late messages', async t => {
  const { h, p, run, event, next } = await fixture(t);
  const modified = fileUri(p.path);
  const comparison = (id, diffVersion) => ({
    kind: 'diff', id, original: 'saved:/' + id, modified, title: id, diffVersion,
  });
  const show = (version, text = 'one\ntwo\nthree') => {
    const tabs = [comparison('first', 10), comparison('second', version)];
    for (const tab of tabs) h.send({ type: 'diffDocument', tabId: tab.id, modified,
      version: tab.diffVersion, text });
    h.send({ type: 'tabs', tabs, active: 0, groups: [
      { id: 1, indices: [0], active: 0 }, { id: 2, indices: [1], active: 1 },
    ] });
  };
  show(11);
  run('create', 2, 1, 4);
  const open = await next();
  assert.deepEqual([open.op, open.tabId, open.uri, open.diffVersion, open.line, open.path],
    ['open', 'second', modified, 11, 1, undefined]);
  show(11);
  run('post', 'pending');
  const post = await next();
  assert.equal(post.op, 'post');
  show(12);
  assert.deepEqual(await next(), { type: 'editorInset', op: 'dispose', handle: open.handle });
  assert.equal(await h.message(), false);
  h.result(post, true);
  event(open, 'message', 'ready');
  event(open, 'dispose');
  run('count');
  assert.equal(await h.message(), 1);
  run('create', 2, 0, 1);
  assert.equal((await next()).diffVersion, 12);
  show(13, 'other snapshot');
  assert.equal((await next()).op, 'dispose');
  run('create', 2);
  run('count');
  assert.equal(await h.message(), 3, 'shared live document mismatches the immutable snapshot');
  show(undefined);
  run('create', 2);
  run('count');
  assert.equal(await h.message(), 4, 'unversioned comparisons cannot accept insets');
  assert.ok(!h.pendingTypes().includes('editorInset'));
  await h.stop();
});

test('a shared file revision disposes the inset while matching editor snapshots keep it', async t => {
  const { h, p, run, next } = await fixture(t);
  const modified = fileUri(p.path);
  const tab = { kind: 'diff', id: 'review', original: 'saved:/base', modified, title: 'Review', diffVersion: 8 };
  const document = { type: 'document', path: p.path, version: 1, languageId: 'javascript',
    text: 'one\ntwo\nthree', active: false, dirty: false, tabId: 'left' };
  h.send({ type: 'diffDocument', tabId: tab.id, modified, version: 8, text: document.text });
  h.send({ type: 'tabs', tabs: [tab], active: 0, groups: [{ id: 1, indices: [0], active: 0 }] });
  run('create');
  const open = await next();
  h.send(document);
  run('html', 'updated');
  assert.equal((await next()).html, 'updated');
  h.send({ ...document, version: 2, text: 'updated' });
  assert.deepEqual(await next(), { type: 'editorInset', op: 'dispose', handle: open.handle });
  run('count');
  assert.equal(await h.message(), 1);
  await h.stop();
});
