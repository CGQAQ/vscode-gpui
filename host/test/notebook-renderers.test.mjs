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
    assert.match(dynamic.renderer.modules.find(m => m.id === 'test.chart').src, /^(vscode-resource:\/\/local|https:\/\/vscode-resource.local)\/.+chart.mjs$/);
    assert.equal(readonly.renderer.modules.find(m => m.id === 'test.readonly').messaging, false);
    assert.equal(escaped.renderer, undefined);
    const send = (op, fields = {}) => h.send({ type: 'notebook', id, op, rendererId: 'test.chart', ...fields });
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
    token: b.token, rendererId: 'test.chart', message: { echo: 'live', notebook: b.path } });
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

test('kernel preload capabilities, renderer inheritance and per-module messaging', async t => {
  const p = project(t);
  const h = await launch(t, p, extension, renderer, resolve('test/notebook-renderer-inheritance'));
  const path = join(p.root, 'metrics.gpchart');
  writeFileSync(path, JSON.stringify([chart.mime, 'application/vnd.test.format', 'application/vnd.test.optional', 'application/absent']));
  h.send({ type: 'notebook', op: 'open', path });
  const { event: { id, cells } } = await h.next('notebook');
  const [base, hard, optional, absent] = cells[0].previews;
  const { token, modules, preloads } = base.renderer;
  assert.equal(base.renderer.id, 'test.chart');
  assert.equal(hard.renderer.id, 'test.format');
  assert.equal(optional.renderer.id, 'test.optional');
  assert.equal(absent.renderer, undefined);
  assert.deepEqual(preloads.map(script => script.src.split('/').pop()), ['static.mjs', 'kernel.mjs']);
  assert.deepEqual(modules.map(m => m.id), ['test.chart', 'test.readonly', 'test.decorator', 'test.format', 'test.optional', 'test.broken']);
  assert.equal(modules.find(m => m.id === 'test.decorator').parent, 'test.chart');
  const send = (op, rendererId, message) => h.send({ type: 'notebook', op, id, token, rendererId, message });
  send('kernelMessage', undefined, 'probe');
  const kernel = (await h.next('notebook')).event;
  assert.equal(kernel.message.metrics, 'probe');
  assert.equal(kernel.rendererId, undefined);
  // Replies from the controller fan out to all three panels in this editor.
  for (let i = 0; i < 2; i++) assert.equal((await h.next('notebook')).event.message.metrics, 'probe');
  send('rendererReady', 'test.chart');
  send('rendererReady', 'test.decorator');
  send('rendererMessage', 'test.decorator', 'metrics');
  assert.deepEqual((await h.next('notebook')).event, {
    op: 'rendererMessage', id, token, rendererId: 'test.decorator', message: { decorator: 'metrics' },
  });
  send('rendererDisabled', 'test.decorator');
  send('rendererMessage', 'test.decorator', 'disabled');
  send('rendererMessage', 'test.chart', 'still active');
  assert.equal((await h.next('notebook')).event.message.echo, 'still active');
  send('close');
  const plain = join(p.root, 'no-kernel.gpnb');
  save(plain, [[chart]]);
  h.send({ type: 'notebook', op: 'open', path: plain });
  const fallback = (await h.next('notebook')).event.cells[0].previews[0].renderer;
  assert.equal(fallback.id, 'test.chart');
  assert.deepEqual(fallback.modules.map(m => m.id), ['test.chart', 'test.readonly', 'test.optional']);
  await h.stop();
});
