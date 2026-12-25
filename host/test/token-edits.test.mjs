import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { changeTokens, tokenBaselines } from '../src/token-baselines.mjs';
import { launch, project } from './helpers.mjs';

const numbers = values => Uint32Array.from(values);

test('changes of tokens go into the numbers from before', () => {
  const change = (...edits) => {
    const result = changeTokens(numbers([1, 2, 3, 4]), edits.map(([start, deleteCount, data]) => ({ start, deleteCount, data: data && numbers(data) })));
    return result && [...result];
  };
  assert.deepEqual(change(), [1, 2, 3, 4]);
  assert.deepEqual(change([0, 1], [2, 0, [7, 8]], [3, 1, [9]]), [2, 7, 8, 3, 9]);
  assert.deepEqual(change([4, 0, [5]]), [1, 2, 3, 4, 5]);
  assert.deepEqual(change([3, 9]), [1, 2, 3]);
  assert.equal(change([5, 0, [5]]), undefined);
  assert.equal(change([2, 1], [1, 1]), undefined);
});

test('only the last tokens of a file stay, and the rest is given back', () => {
  const released = [];
  const all = tokenBaselines((handle, id) => released.push(handle + '#' + id));
  all.keep(1, 'a', 'x', numbers([1]));
  all.keep(1, 'a', 'y', numbers([2]));
  assert.deepEqual(released, ['1#x']);
  assert.equal(all.take(1, 'a').id, 'y');
  assert.equal(all.take(1, 'a'), undefined);
  for (let i = 0; i < 41; i++) all.keep(2, 'file' + i, i, numbers([]));
  assert.deepEqual(released, ['1#x', '2#0']);
  all.forget(2);
  assert.equal(all.take(2, 'file40'), undefined);
  assert.equal(released.length, 2);
});

test('a provider is only asked for what has changed, and extensions still get everything', async t => {
  const p = project(t), h = await launch(t, p, resolve('test/token-edits-fixture'));
  const doc = { type: 'document', path: p.path, version: 1, text: 'one two', active: true, languageId: 'plaintext', explicitLanguage: true };
  h.send(doc);
  let session = 0;
  async function tokens(version, text = doc.text) {
    if (version > 1) h.send({ ...doc, version, text, dirty: true });
    // A provider that comes, or another text, drops requests.
    for (;;) {
      h.send({ type: 'semanticTokens', session: ++session, path: p.path, version, start: { line: 0, character: 0 }, end: { line: 0, character: text.length } });
      const reply = await h.next('semanticTokens', 'refreshSemanticTokens');
      if (reply.type === 'semanticTokens' && reply.session === session && reply.data.length) return reply.data.filter((_, i) => i % 5 < 3);
    }
  }
  async function asked() {
    h.command('tokens.asked');
    return h.message();
  }
  assert.deepEqual(await tokens(1), [0, 0, 3, 0, 4, 3]);
  await asked();
  assert.deepEqual(await tokens(2, 'one two four'), [0, 0, 3, 0, 4, 3, 0, 4, 4]);
  assert.deepEqual(await asked(), ['edits 1']);
  h.command('tokens.api');
  assert.deepEqual(await h.message(), [0, 0, 3, 0, 0, 0, 4, 3, 0, 0, 0, 4, 4, 0, 0]);
  assert.deepEqual(await asked(), ['all']);
  assert.deepEqual(await tokens(3, 'two four'), [0, 0, 3, 0, 4, 4]);
  assert.deepEqual(await asked(), ['edits 2']);
  // Changes that don't fit are nothing to show, and the next request starts again.
  h.command('tokens.break');
  h.send({ ...doc, version: 4, text: 'two', dirty: true });
  assert.deepEqual(await tokens(5, 'one'), [0, 0, 3]);
  assert.equal((await asked()).at(-1), 'all');
  await h.stop();
});
