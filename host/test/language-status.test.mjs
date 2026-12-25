import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

test('language status follows selectors, identity, editor and mode changes', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/language-status-fixture'));
  const document = { type: 'document', path: p.path, text: 'source', version: 1,
    dirty: false, active: true, languageId: 'javascript', explicitLanguage: true };
  const next = () => h.next('languageStatus');
  const click = status => h.send({ type: 'languageStatusAction', id: status.items[0].id, revision: status.revision });
  h.send(document);
  h.command('languageState.start');
  assert.equal((await next()).items.length, 1);
  const first = await next();
  const [index, ready] = first.items;
  assert.deepEqual([index.severity, index.busy, index.detail, index.command],
    [2, true, 'Scanning workspace files', 'Rebuild index']);
  assert.equal(ready.parts[0].iconId, 'check');
  assert.equal(ready.severity, 1);
  assert.equal(index.arguments, undefined);
  click(first);
  assert.deepEqual(await h.message(), ['rebuild', true]);
  h.command('languageState.replace');
  const second = await next();
  assert.equal(second.items[0].severity, 3);
  assert.equal(second.items[0].busy, false);
  click(first);
  click(second);
  assert.deepEqual(await h.message(), ['rebuild', false]);
  h.send({ ...document, path: resolve(p.root, 'other.js') });
  const third = await next();
  assert.equal(third.items.length, 2);
  click(second);
  h.send({ ...document, languageId: 'plaintext' });
  assert.deepEqual((await next()).items.map(item => item.id), [ready.id]);
  h.send({ type: 'blur' });
  assert.deepEqual((await next()).items, []);
  h.send(document);
  const fourth = await next();
  assert.equal(fourth.items.length, 2);
  // Another window tells about its own editor. This one goes on as before.
  h.send({ type: 'languageStatusWindows', front: 1, others: [{ window: 2, path: resolve(p.root, 'notes.txt'), language: 'plaintext' }] });
  const both = [await next(), await next()], [own, other] = both;
  assert.deepEqual(both.map(status => [status.window, status.items.length]), [[1, 2], [2, 2]]);
  click(other);
  assert.deepEqual(await h.message(), ['rebuild', false]);
  // The focus goes there, and what is shown stays valid.
  h.send({ type: 'languageStatusWindows', front: 2, others: [{ window: 1, path: p.path, language: 'javascript' }] });
  h.send({ ...document, path: resolve(p.root, 'notes.txt'), languageId: 'plaintext' });
  click(other);
  assert.deepEqual(await h.message(), ['rebuild', false]);
  click(own);
  assert.deepEqual(await h.message(), ['rebuild', false]);
  click(fourth);
  // It is alone again.
  h.send({ type: 'languageStatusWindows', front: 2, others: [] });
  h.command('languageState.remove');
  assert.equal((await next()).items.length, 1);
  click(fourth);
  h.command('languageState.done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});
