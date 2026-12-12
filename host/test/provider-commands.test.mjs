import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/provider-fixture'));
  const doc = { type: 'document', path: p.path, active: true, version: 1, languageId: 'javascript',
    explicitLanguage: true, text: 'var value = 2;\r\n', dirty: true };
  h.send(doc);
  function run(options) {
    h.send({ type: 'command', id: 'test.providers', args: [options] });
    return h.message();
  }
  async function background() {
    const request = await h.next('open');
    assert.equal(request.path, join(p.root, 'other.js'));
    assert.equal(request.background, true);
    h.send({ ...doc, path: request.path, text: 'var value = 1;\r\n', active: false });
    h.result(request);
    return request.path;
  }
  return { h, doc, run, background };
}

test('Code action queries preserve selections, kind hierarchy, diagnostics, resolve budget and private command arguments', async t => {
  const { h, doc, run } = await setup(t);
  const quick = await run({ only: 'quickfix', count: 1 });
  assert.deepEqual(quick.seen, [[doc.path, true, 0, 3, 'quickfix', true, true]]);
  assert.deepEqual(quick.list, [
    ['Problem', 'quickfix', null, 'fixed', true],
    ['Preferred', 'quickfix', true, false, false],
    ['Other', 'quickfix.specific', null, false, false],
  ]);
  assert.deepEqual(quick.resolved, ['Problem']);
  assert.equal(quick.runs, 0);
  const plain = await run({ range: true });
  assert.equal(plain.seen[0][1], false);
  assert.deepEqual(plain.resolved, []);
  assert.deepEqual(plain.list.slice(-2), [['test.opaque', true], ['Organize', 'source.organizeImports', null, false, false]]);
  assert.deepEqual((await run({ only: 'source.organizeImports' })).seen, ['source']);
  assert.deepEqual((await run({ only: 'refactor' })).list, []);
  await h.stop();
});

test('Code action ranges clamp to the model and expand split surrogate pairs without extending a point', async t => {
  const { h, doc, run } = await setup(t);
  h.send({ ...doc, version: 2, text: 'a🍎bc' });
  for (const [start, end, expected] of [[2, 2, [1, 1]], [0, 2, [0, 3]], [2, 90, [1, 5]]]) {
    const result = await run({ only: 'quickfix', range: [0, start, 0, end] });
    assert.deepEqual(result.seen[0].slice(2, 4), expected);
  }
  await h.stop();
});

test('Rename preparation provides typed ranges, explicit placeholders, word fallback and provider rejection', async t => {
  const { h, run } = await setup(t);
  assert.deepEqual(await run({ mode: 'prepare' }), [true, 0, 3, 'var']);
  assert.deepEqual(await run({ mode: 'prepare', column: 4 }), [true, 0, 3, 'custom']);
  assert.deepEqual(await run({ mode: 'prepare', column: 7 }), [true, 4, 9, 'value']);
  assert.match(await run({ mode: 'prepare', column: 5 }), /Cannot rename here/);
  assert.match(await run({ mode: 'rename', column: 5 }), /Cannot rename here/);
  assert.equal(await run({ mode: 'rename' }), 'newName');
  await h.stop(/Error: Cannot rename here/g);
});

test('Exclusive providers delegate through recursive API commands and locations are deduplicated', async t => {
  const { h, run } = await setup(t);
  const result = await run({ mode: 'recursive' });
  assert.deepEqual(result.outer, ['file', 'test-data']);
  assert.deepEqual(result.result, ['Definition', 'Declaration', 'TypeDefinition', 'Implementation', 'Reference', 'Hover']
    .map(kind => [kind, 1, true]));
  await h.stop();
});

test('Structural diff receives typed changes from provider-backed and background files', async t => {
  const { h, run, background } = await setup(t);
  const expected = ['file', true, 3, 12, '2', false, true];
  assert.deepEqual(await run({ mode: 'diff' }), expected);
  h.send({ type: 'command', id: 'test.providers', args: [{ mode: 'diff', other: true }] });
  await background();
  assert.deepEqual(await h.message(), expected);
  await h.stop();
});

for (const [mode, kind] of [['wait', 'action'], ['waitingDiff', 'diff']]) {
  test('A model change cancels a pending ' + kind + ' provider and discards its reply', async t => {
    const { h, doc, run } = await setup(t);
    assert.equal(await run({ mode, count: 1 }), 'pending ' + kind);
    h.send({ ...doc, version: 2, text: 'new\n' });
    const results = [await h.message(), await h.message()];
    assert.ok(results.includes('cancelled ' + kind));
    if (mode === 'wait') assert.deepEqual(results.find(r => r?.list).list, []);
    else assert.ok(results.includes(null));
    await h.stop();
  });
}

test('Command discovery exposes public provider aliases and notebook metadata follows serializer registration', async t => {
  const { h, run } = await setup(t);
  const result = await run({ mode: 'commands' });
  const provider = {
    viewType: 'gpui-demo', displayName: 'Demo', filenamePattern: ['*.demo', { include: '*.demo2', exclude: 'skip.demo2' }],
    options: { transientOutputs: false, transientCellMetadata: {}, transientDocumentMetadata: {} },
  };
  assert.equal(result.internal, true);
  assert.equal(result.aliases, true);
  assert.deepEqual(result.before, [provider]);
  assert.deepEqual(result.after, [provider]);
  assert.deepEqual(result.during, [{ ...provider, options: {
    transientOutputs: true, transientCellMetadata: { state: true }, transientDocumentMetadata: {},
  } }]);
  await h.stop();
});
