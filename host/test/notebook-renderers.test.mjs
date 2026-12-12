import assert from 'node:assert/strict';
import { test } from 'node:test';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const extension = resolve('../examples/notebook-extension');
const renderer = resolve('test/notebook-renderer-fixture');
const item = (mime, value) => ({ mime, base64: Buffer.from(value).toString('base64') });
const chart = item('application/vnd.test.chart', '{"title":"hello","value":40}');
const caption = item('text/plain', 'caption');
const save = (path, outputs) => writeFileSync(path, JSON.stringify({
  cells: [{ language: 'plaintext', text: 'source', outputs }],
}));

test('renderer selection, messaging activation and replacement are scoped per live output and editor', async t => {
  const p = project(t);
  const h = await launch(t, p, extension, renderer);
  const open = async name => {
    const path = join(p.root, name + '.gpnb');
    save(path, [[caption, chart], [item('application/static', '{}')], [item('application/escape', '123')]]);
    h.send({ type: 'notebook', op: 'open', path });
    const { event: { id, cells } } = await h.next('notebook');
    const [dynamic, readonly, escaped] = cells[0].previews;
    assert.equal(dynamic.data, chart.base64);
    assert.equal(dynamic.text, 'caption');
    assert.equal(dynamic.renderer.id, 'test.chart');
    assert.match(dynamic.renderer.src, /^(vscode-resource:\/\/local|https:\/\/vscode-resource.local)\/.+chart.mjs$/);
    assert.equal(readonly.renderer.messaging, false);
    assert.equal(escaped.renderer, undefined);
    const send = (op, fields = {}) => h.send({ type: 'notebook', id, op, ...fields });
    const token = dynamic.renderer.token;
    send('rendererReady', { token });
    return { send, id, path, token, readonly: readonly.renderer.token };
  };
  const a = await open('a');
  const b = await open('b');
  a.send('rendererMessage', { token: a.readonly, message: 'blocked' });
  a.send('rendererMessage', { token: b.token, message: 'wrong notebook' });
  b.send('rendererMessage', { token: b.token, message: 'live' });
  assert.deepEqual((await h.next('notebook')).event, { id: b.id, op: 'rendererMessage',
    token: b.token, message: { echo: 'live', notebook: b.path } });
  a.send('run', { handle: 0 });
  let update = (await h.next('notebook')).event;
  assert.equal(update.preservePreview, true);
  while (update.running) update = (await h.next('notebook')).event;
  assert.equal(update.output, 'SOURCE');
  a.send('rendererMessage', { token: a.token, message: 'stale' });
  b.send('rendererMessage', { token: b.token, message: 'remaining' });
  assert.equal((await h.next('notebook')).event.message.echo, 'remaining');
  b.send('close');
  b.send('rendererMessage', { token: b.token, message: 'closed' });
  a.send('save');
  assert.equal((await h.next('notebook')).event.op, 'saved');
  await h.stop();
});

test('renderer previews have a notebook-wide live panel cap and an item byte limit', async t => {
  const p = project(t);
  const path = join(p.root, 'limits.gpnb');
  save(path, [[item(chart.mime, Buffer.alloc(1024 * 1024 + 1)), caption], ...Array(9).fill([chart, caption])]);
  const h = await launch(t, p, extension, renderer);
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { cells } } = await h.next('notebook');
  const previews = cells[0].previews;
  assert.deepEqual(previews[0], { text: 'caption' });
  assert.equal(previews.filter(part => part.renderer).length, 8);
  assert.deepEqual(previews.at(-1), { text: 'caption' });
  await h.stop();
});
