import assert from 'node:assert/strict';
import { mkdirSync, renameSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const command = 'workbench.action.semanticSearch';

async function fixture(t, multi = false) {
  const p = project(t);
  const root = multi ? join(p.dir, 'second') : p.root;
  if (multi) {
    mkdirSync(root);
    p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([{ path: p.root, name: 'First' }, { path: root, name: 'Second' }]) };
  }
  const path = join(root, 'test.js');
  writeFileSync(path, 'source');
  writeFileSync(join(p.dir, 'outside.js'), 'source');
  symlinkSync(p.dir, join(root, 'link'), 'junction');
  mkdirSync(join(root, 'node_modules'));
  writeFileSync(join(root, 'node_modules/dep.js'), 'source');
  mkdirSync(join(root, '.vscode'));
  writeFileSync(join(root, '.vscode/settings.json'), '{"search.exclude":{"**/excluded.js":true}}');
  writeFileSync(join(root, 'excluded.js'), 'source');
  const h = await launch(t, p, 'test/semantic-search-fixture');
  const control = op => h.send({ type: 'command', id: 'semantic.control', args: [op] });
  const calls = () => { control('calls'); return h.message(); };
  async function begin(query = 'private-query') {
    h.send({ type: 'command', id: command, args: ['cannot supply query'] });
    if (multi) {
      const roots = await h.next('pick');
      assert.deepEqual(roots.items.map(item => item.label), ['First', 'Second']);
      h.result(roots, 1);
    }
    const input = await h.next('pick');
    assert.match(input.options.prompt, /local\.semantic/);
    assert.equal(input.items, undefined);
    h.result(input, query);
    const consent = await h.next('modalMessage');
    assert.match(consent.text, /local\.semantic/);
    assert.ok(consent.detail.includes(root) && consent.detail.includes(query));
    assert.equal(consent.buttons[0].isCloseAffordance, true);
    return consent;
  }
  const allow = consent => h.result(consent, consent.buttons.find(button => button.label === 'Allow Once').handle);
  const stop = async () => assert.doesNotMatch(await h.stop(), /private-query|private-provider/);
  return { h, p, path, root, control, calls, begin, allow, stop };
}

test('lazy AI text provider matches obey scope and exclusions and open the selected UTF-16 source range', async t => {
  const { h, path, root, calls, begin, allow, stop } = await fixture(t);
  assert.ok(h.ready.builtinCommands.some(c => c.id === command));
  assert.equal((await h.next('menus')).palette[command], 0xffffffff);
  const consent = await begin();
  assert.match(consent.detail, /Local Index/);
  assert.deepEqual((await calls()).calls, []);
  allow(consent);
  const results = await h.next('pick');
  assert.match(results.title, /Local Index Results.*limit reached/);
  assert.deepEqual(results.items.map(i => i.label), ['test.js:1:2', 'queue']);
  assert.equal(results.items[0].description, 'source');
  h.result(results, 0);
  const open = await h.next('open');
  assert.equal(open.path, path);
  h.send({ type: 'document', path, active: true, text: 'source', languageId: 'javascript', version: 1 });
  h.result(open);
  const selection = await h.next('selection');
  assert.deepEqual([selection.anchor, selection.activePosition], [{ line: 0, character: 1 }, { line: 0, character: 4 }]);
  assert.deepEqual((await calls()).calls, [{
    query: 'private-query', name: 'Local Index', folder: root, count: 1, max: 100, followSymlinks: false,
  }]);
  await stop();
});

test('keyword searches require fresh approval for the selected workspace folder', async t => {
  const { h, root, calls, begin, allow, stop } = await fixture(t, true);
  allow(await begin());
  const results = await h.next('pick');
  h.result(results, results.items.find(i => i.label === 'queue').handle);
  const next = await h.next('modalMessage');
  assert.match(next.detail, /Query queue/);
  assert.equal((await calls()).calls.length, 1);
  allow(next);
  h.result(await h.next('pick'), undefined, false);
  assert.deepEqual((await calls()).calls.map(c => [c.query, c.folder, c.count]), [
    ['private-query', root, 1], ['queue', root, 1],
  ]);
  await stop();
});

test('refusal, disposal and ordinary searches never send the query to the AI provider', async t => {
  const { h, path, begin, control, calls, stop } = await fixture(t);
  h.result(await begin(), 0);
  control('ordinary');
  assert.deepEqual(await h.message(), { results: [path], calls: [] });
  const pending = await begin();
  control('replace');
  assert.equal(await h.message(), 'done');
  h.result(pending, 1);
  assert.deepEqual((await calls()).calls, []);
  const replacement = await begin();
  assert.match(replacement.detail, /Replacement/);
  h.result(replacement, undefined, false);
  control('dispose');
  assert.equal(await h.message(), 'done');
  h.command(command);
  assert.match((await h.next('message')).text, /No AI text search provider/);
  await stop();
});

test('progress cancellation reaches the provider and replacement invalidates a displayed result', async t => {
  const { h, begin, allow, control, calls, stop } = await fixture(t);
  control('wait');
  assert.equal(await h.message(), 'done');
  allow(await begin());
  const progress = await h.next('progress');
  assert.ok(progress.cancellable && !progress.done);
  assert.equal(await h.message(), 'started');
  h.send({ type: 'cancelProgress', id: progress.id });
  assert.equal(await h.message(), 'cancelled');
  assert.ok((await h.next('progress')).done);
  assert.equal((await calls()).cancelled, 1);
  control('normal');
  assert.equal(await h.message(), 'done');
  allow(await begin());
  const results = await h.next('pick');
  assert.deepEqual(results.items.map(i => i.label), ['test.js:1:2', 'queue']);
  control('replace');
  assert.equal((await h.next('dismissPick')).requestId, results.requestId);
  assert.equal(await h.message(), 'done');
  h.result(results, 0);
  assert.equal((await calls()).calls.length, 2);
  assert.ok(!h.pendingTypes().includes('open'));
  await stop();
});

test('provider errors are private, and a changed file or workspace cannot reuse consent', async t => {
  const { h, p, root, path, begin, allow, control, calls, stop } = await fixture(t);
  control('error');
  assert.equal(await h.message(), 'done');
  allow(await begin());
  assert.equal((await h.next('message')).text, 'The AI text search could not be completed.');
  control('normal');
  assert.equal(await h.message(), 'done');
  allow(await begin());
  const results = await h.next('pick');
  writeFileSync(path, 'replaced file');
  h.result(results, 0);
  assert.match((await h.next('message')).text, /result changed/);
  const consent = await begin();
  renameSync(root, join(p.dir, 'original'));
  mkdirSync(root);
  allow(consent);
  assert.match((await h.next('message')).text, /no longer trusted/);
  assert.equal((await calls()).calls.length, 2);
  assert.ok(!h.pendingTypes().includes('open'));
  await stop();
});

test('supersession cancels a running query, and an empty replacement returns no stale results', async t => {
  const { h, begin, allow, control, calls, stop } = await fixture(t);
  control('wait');
  assert.equal(await h.message(), 'done');
  allow(await begin());
  assert.equal(await h.message(), 'started');
  const replacement = await begin('second');
  assert.equal(await h.message(), 'cancelled');
  control('empty');
  assert.equal(await h.message(), 'done');
  allow(replacement);
  assert.match((await h.next('message')).text, /No matching files/);
  assert.equal((await calls()).cancelled, 1);
  assert.ok(!h.pendingTypes().includes('pick'));
  await stop();
});

test('cancelled or malformed input never requests approval or invokes a provider', async t => {
  const { h, calls, stop } = await fixture(t);
  h.command(command);
  h.result(await h.next('pick'), undefined, false);
  h.command(command);
  h.result(await h.next('pick'), 'a'.repeat(1025));
  assert.match((await h.next('message')).text, /1,024 characters/);
  assert.deepEqual((await calls()).calls, []);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await stop();
});

test('a workbench without eligible providers does not add an AI search command', async t => {
  const h = await launch(t, project(t));
  assert.ok(!h.ready.builtinCommands.some(c => c.id === command));
  await h.stop();
});
