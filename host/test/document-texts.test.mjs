import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import test from 'node:test';
import { createDocumentTexts } from '../src/document-texts.mjs';
import { launch, project } from './helpers.mjs';

test('a part of a text goes into the last one', () => {
  const whole = createDocumentTexts();
  const first = { type: 'document', path: '/a', version: 1, text: 'a😀b\r\nc' };
  assert.deepEqual(whole(first), first);
  const save = { type: 'save', path: '/a', text: 'other' };
  assert.equal(whole(save), save);
  assert.deepEqual(whole({ type: 'document', path: '/a', version: 2, text: 'é', within: [1, 3] }),
    { type: 'document', path: '/a', version: 2, text: 'aéb\r\nc' });
  // Another view of the file with the same text.
  assert.equal(whole({ type: 'document', path: '/a', text: '', within: [6, 6] }).text, 'aéb\r\nc');
  assert.equal(whole({ type: 'document', path: '/b', text: 'new' }).text, 'new');
  assert.equal(whole({ type: 'document', path: '/b', text: '', within: [0, 3] }).text, '');
});

test('extensions hear about a change of which only a part was sent', async t => {
  const p = project(t), h = await launch(t, p, resolve('test/tracked-edits-fixture'));
  const heard = async (version, event) => {
    h.send({ type: 'document', path: p.path, version, languageId: 'javascript', active: true, crlf: true, ...event });
    return (await h.next('message')).text;
  };
  const text = 'ab\r\n'.repeat(5000);
  h.send({ type: 'document', path: p.path, version: 1, languageId: 'javascript', active: true, crlf: true, text });
  h.command('test.tracked.ready');
  assert.equal((await h.next('message')).text, 'ready');
  assert.equal(await heard(2, { text: '😀', within: [4001, 4002], spans: [{ start: 3001, end: 3002, length: 2 }] }),
    '[[1000,1,1000,2,4001,1,"😀"]]20001');
  assert.equal(await heard(3, { text: 'c\r\n', within: [20001, 20001], spans: [{ start: 15001, end: 15001, length: 2 }] }),
    '[[5000,0,5000,0,20001,0,"c\\r\\n"]]20004');
  // Then a cursor moves, which says nothing about the text.
  h.send({ type: 'selection', path: p.path, version: 3, anchor: { line: 0, character: 1 }, activePosition: { line: 0, character: 1 } });
  assert.equal(await heard(4, { text: '', within: [0, 4], spans: [{ start: 0, end: 3, length: 0 }] }),
    '[[0,0,1,0,0,4,""]]20000');
  await h.stop();
});
