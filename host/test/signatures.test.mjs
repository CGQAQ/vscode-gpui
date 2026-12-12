import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function setup(t, text = 'pair()', name = 'signatures.js') {
  const p = project(t);
  const h = await launch(t, p, resolve('test/signature-fixture'));
  const doc = {
    type: 'document', path: resolve(p.root, name), active: true, languageId: 'javascript',
    explicitLanguage: true, version: 0, dirty: false,
  };
  const edit = (text, character) => {
    const pos = { line: 0, character };
    h.send(Object.assign(doc, { text, anchor: pos, activePosition: pos, version: doc.version + 1 }));
  };
  edit(text, 5);
  const request = (session, triggerCharacter, previous, activeSignature) => h.send({
    type: 'signature', path: doc.path, version: doc.version, position: doc.activePosition, session,
    automatic: triggerCharacter !== undefined, triggerCharacter, previous, activeSignature,
  });
  const ask = async (...args) => {
    request(...args);
    const result = await h.next('signatures');
    assert.equal(result.path, doc.path);
    assert.equal(result.version, doc.version);
    assert.equal(result.session, args[0]);
    return result;
  };
  const contexts = () => {
    h.command('test.signatureContexts');
    return h.message();
  };
  return { h, edit, request, ask, contexts };
}

test('manual signature help preserves overloads, UTF-16 parameter spans and documentation', async t => {
  const { h, ask, contexts } = await setup(t);
  const result = await ask(1);
  assert.equal(result.activeSignature, 0);
  assert.equal(result.activeParameter, 0);
  assert.deepEqual(result.signatures, [{
    label: 'pair(😀left, right)', documentation: { kind: 'markdown', value: 'Make a **pair**.' },
    parameters: [
      { label: '😀left', documentation: 'First value.' },
      { label: [13, 18], documentation: { kind: 'markdown', value: 'Second **value**.' } },
    ],
  }, {
    label: 'pair(first, second)', documentation: 'Alternate overload.',
    parameters: [{ label: 'first' }, { label: 'second' }], activeParameter: 0,
  }]);
  const first = result.signatures[0];
  assert.equal(first.label.slice(...first.parameters[1].label), 'right');
  h.command('test.triggerSignature');
  await h.next('triggerSignature');
  h.command('test.signatureApi');
  assert.deepEqual(await h.message(), [first.label, [13, 18], true]);
  assert.deepEqual(await contexts(), [[1, null, false, null, false], [1, '?', false, null, false]]);
  await h.stop();
});

test('automatic triggers honor metadata, retain provider identity and follow overload selection', async t => {
  const { h, edit, ask, contexts } = await setup(t);
  assert.deepEqual((await ask(1, '.')).signatures, []);
  assert.deepEqual((await ask(2, ',')).signatures, []);
  assert.equal((await ask(3, '(')).signatures.length, 2);
  edit('pair(1)', 6);
  assert.equal((await ask(4, '1', 3, 1)).activeSignature, 1);
  edit('pair(1,)', 7);
  const next = await ask(5, ',', 4, 1);
  assert.equal(next.activeParameter, 1);
  assert.equal(next.signatures[1].activeParameter, 1);
  assert.equal(next.activeSignature, 1);
  h.send({ type: 'dismissSignature', session: 5 });
  assert.deepEqual((await ask(6, ',', 5, 1)).signatures, []);
  assert.deepEqual(await contexts(), [
    [2, '(', false, null, false], [3, null, true, 1, true], [2, ',', true, 1, true],
  ]);
  await h.stop();
});

test('dismissal, superseding requests and edits cancel providers without publishing stale hints', async t => {
  const { h, request, ask, edit } = await setup(t, 'wait()');
  request(1);
  assert.equal(await h.message(), 'waiting');
  h.send({ type: 'dismissSignature', session: 1 });
  assert.equal(await h.message(), 'cancelled');
  request(2);
  assert.equal(await h.message(), 'waiting');
  assert.deepEqual((await ask(3, '.')).signatures, []);
  assert.equal(await h.message(), 'cancelled');
  request(4);
  assert.equal(await h.message(), 'waiting');
  edit('pair()', 5);
  assert.equal(await h.message(), 'cancelled');
  assert.equal((await ask(5)).signatures.length, 2);
  h.command('test.signatureDispose');
  assert.deepEqual((await h.next('signatures')).signatures, []);
  assert.deepEqual((await ask(6)).signatures, []);
  await h.stop();
});

test('a signature provider does not run for files outside its document selector', async t => {
  const { h, ask, contexts } = await setup(t, 'pair()', 'other.js');
  assert.deepEqual((await ask(1)).signatures, []);
  assert.deepEqual(await contexts(), []);
  await h.stop();
});
