import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/tracked-edits-fixture');
const file = (p, text, version, more) =>
  ({ type: 'document', path: p.path, text, version, languageId: 'javascript', active: true, ...more });

test('extensions hear about every edit of a change, with the line ends of the file', async t => {
  const p = project(t), h = await launch(t, p, fixture);
  const heard = async event => (h.send(event), (await h.next('message')).text);
  h.send(file(p, 'a\nb\nc', 1));
  h.command('test.tracked.ready');
  assert.equal((await h.next('message')).text, 'ready');
  // Three cursors type a letter.
  const typed = [1, 3, 5].map(at => ({ start: at, end: at, length: 1 }));
  assert.equal(await heard(file(p, 'ax\nbx\ncx', 2, { spans: typed })),
    '[[2,1,2,1,5,0,"x"],[1,1,1,1,3,0,"x"],[0,1,0,1,1,0,"x"]]8');
  // A file with other line ends counts them in its offsets.
  assert.equal(await heard(file(p, 'ax\r\nbx\r\ncx', 3, { crlf: true })), '[[0,0,2,2,0,8,"ax\\r\\nbx\\r\\ncx"]]10');
  const lines = [{ start: 0, end: 1, length: 2 }, { start: 5, end: 6, length: 3 }];
  assert.equal(await heard(file(p, 'aax\r\nbxy\r\n\r\ncx', 4, { crlf: true, spans: lines })),
    '[[1,2,2,0,6,2,"y\\r\\n\\r\\n"],[0,0,0,1,0,1,"aa"]]14');
  // Without edits that lead to the new text, the difference is one change.
  assert.equal(await heard(file(p, 'aax\r\nbxy', 5, { crlf: true, spans: [{ start: 0, end: 0, length: 1 }] })),
    '[[1,3,3,2,8,6,""]]8');
  await h.stop();
});

test('formatting and edits of extensions say how the text changes', async t => {
  const p = project(t), h = await launch(t, p, fixture);
  let version = 1;
  const accept = async edit => {
    h.send(file(p, edit.text, ++version, { crlf: edit.crlf ?? edit.text.includes('\r'), spans: edit.spans }));
    h.result(edit);
    return (await h.next('message')).text;
  };
  h.send(file(p, 'one\r\ntwo', version, { crlf: true }));
  h.command('test.tracked.edit');
  const edit = await h.next('edit');
  assert.deepEqual([edit.text, edit.format], ['first\r\nnew two', undefined]);
  assert.deepEqual(edit.spans, [{ start: 0, end: 3, length: 5, stays: true }, { start: 4, end: 4, length: 4 }]);
  assert.equal(await accept(edit), '[[1,0,1,0,5,0,"new "],[0,0,0,3,0,3,"first"]]14');
  h.command('editor.action.formatDocument');
  const formatted = await h.next('edit');
  assert.deepEqual([formatted.text, formatted.format], ['first;\r\nnew two;', 'reveal']);
  assert.deepEqual(formatted.spans, [{ start: 5, end: 5, length: 1 }, { start: 13, end: 13, length: 1 }]);
  assert.equal(await accept(formatted), '[[1,7,1,7,14,0,";"],[0,5,0,5,5,0,";"]]16');
  // Cursors keep their offsets in a text that is new as a whole.
  h.send(file(p, 'all', ++version));
  await h.next('message');
  h.command('editor.action.formatDocument');
  const whole = await h.next('edit');
  assert.deepEqual(whole.spans, [{ start: 0, end: 3, length: 5, stays: true }]);
  assert.equal(await accept(whole), '[[0,0,0,3,0,3,"other"]]5');
  // Many edits in a large file take no time.
  const count = 20000;
  h.send(file(p, 'some text\r\n'.repeat(count), ++version, { crlf: true }));
  await h.next('message');
  h.command('editor.action.formatDocument');
  const started = performance.now(), many = await h.next('edit');
  assert.equal(many.spans.length, count + 1);
  assert.deepEqual(many.spans.at(-1), { start: count * 10, end: count * 10, length: 1 });
  assert.ok(performance.now() - started < 4000, 'took ' + (performance.now() - started) + ' ms');
  assert.equal(JSON.parse((await accept(many)).replace(/\d+$/, '')).length, count + 1);
  await h.stop();
});
