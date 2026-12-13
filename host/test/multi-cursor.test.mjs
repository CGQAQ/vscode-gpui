import assert from 'node:assert/strict';
import test from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const selections = [[1, 3, 1, 0], [0, 0, 0, 3], [0, 6, 0, 4]];

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/multi-cursor-fixture'));
  await h.next('menus');
  const doc = { type: 'document', path: p.path, text: 'red 😀\r\nred', version: 14,
    anchor: pos(1, 3), activePosition: pos(1, 0), active: true, languageId: 'plaintext' };
  return { h, doc, inspect: async () => { h.command('test.inspectCursors'); return h.message(); } };
}

test('extension selections and native selection-only changes round-trip all active ends', async t => {
  const { h, doc, inspect } = await setup(t);
  h.send(doc);
  const menus = await h.next('menus');
  assert.equal(menus.palette['test.inspectCursors'], 0xffff0000);
  h.command('test.selectCursors');
  const event = await h.next('selection');
  assert.deepEqual(event, {
    type: 'selection', path: doc.path, version: 14, anchor: doc.anchor, activePosition: doc.activePosition,
    secondary: [[pos(0, 0), pos(0, 3)], [pos(0, 6), pos(0, 4)]],
  });
  h.send(event);
  h.send(event);
  h.send({ ...event, version: 13, secondary: [] });
  assert.deepEqual(await inspect(), { cursors: selections, count: 1, last: selections, selected: ['red', 'red', '😀'] });
  h.send({ ...event, secondary: event.secondary.slice(0, 1) });
  assert.deepEqual((await inspect()).cursors, selections.slice(0, 2));
  h.send({ ...doc, version: 15 });
  const result = await inspect();
  assert.equal(result.count, 3);
  assert.deepEqual(result.cursors, selections.slice(0, 1));
  await h.stop();
});

test('document snapshots preserve multiple selections and awaited commands see native replies', async t => {
  const { h, doc, inspect } = await setup(t);
  h.send({ ...doc, secondary: [[pos(0, 0), pos(0, 3)], [pos(0, 6), pos(0, 4)]] });
  assert.deepEqual((await inspect()).cursors, selections);
  h.send({ type: 'command', id: 'test.inspectCursors', args: ['removeSecondaryCursors'] });
  const action = await h.next('multiCursor');
  assert.equal(action.path, doc.path);
  assert.equal(action.command, 'removeSecondaryCursors');
  assert.equal(action.version, doc.version);
  h.send({ ...doc, type: 'selection', secondary: [] });
  h.result(action);
  assert.deepEqual((await h.message()).cursors, selections.slice(0, 1));
  await h.stop();
});

test('native line commands publish edited documents before resolving executeCommand', async t => {
  const { h, doc } = await setup(t);
  const secondary = [[pos(0, 0), pos(0, 3)], [pos(0, 6), pos(0, 4)]];
  h.send({ ...doc, secondary });
  const command = 'editor.action.transformToUppercase';
  h.send({ type: 'command', id: 'test.inspectCursors', args: [command] });
  const action = await h.next('editorCommand');
  assert.equal(action.path, doc.path);
  assert.equal(action.command, command);
  assert.equal(action.version, doc.version);
  h.send({ ...doc, version: 15, secondary, text: 'RED 😀\r\nRED' });
  h.result(action);
  const result = await h.message();
  assert.deepEqual(result.cursors, selections);
  assert.deepEqual(result.selected, ['RED', 'RED', '😀']);
  h.send({ type: 'command', id: 'test.inspectCursors',
    args: ['editor.action.trimTrailingWhitespace', { reason: 'auto-save' }] });
  const trim = await h.next('editorCommand');
  assert.equal(trim.autoSave, true);
  assert.equal(trim.version, 15);
  h.result(trim);
  assert.deepEqual((await h.message()).cursors, selections);
  await h.stop();
});
