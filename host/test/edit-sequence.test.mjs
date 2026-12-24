import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdtempSync, writeFileSync, readFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/edit-sequence-fixture');
const send = (h, ...args) => h.send({ type: 'command', id: 'test.sequence', args });
const file = (p, text, version) => ({ type: 'document', path: p.path, text, version, languageId: 'javascript', active: true });
const next = h => h.next('workspaceEditSequence');

test('sequence uses one initial version and relative steps, carrying cross-call undo metadata', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send(file(p, '', 3));
  send(h, 'seed');
  const seed = await next(h);
  assert.deepEqual(seed.steps, [
    { text: 'hell', crlf: false, spans: [{ start: 0, end: 0, length: 4 }], undoStopBefore: true, undoStopAfter: false },
  ]);
  h.send(file(p, 'hell', 4));
  h.result(seed);
  assert.equal(await h.message(), true);
  send(h, 'append');
  const batch = await next(h);
  assert.deepEqual(batch.target, { kind: 'file', path: p.path, version: 4 });
  assert.deepEqual(batch.steps, [
    { text: 'hello', crlf: false, spans: [{ start: 4, end: 4, length: 1 }], undoStopBefore: false, undoStopAfter: false },
    { text: 'hello world', crlf: false, spans: [{ start: 5, end: 5, length: 6 }], undoStopBefore: true, undoStopAfter: false },
    { text: 'hello world!', crlf: false, spans: [{ start: 11, end: 11, length: 1 }], undoStopBefore: true, undoStopAfter: true },
  ]);
  h.send(file(p, '# hell', 5));
  h.result(batch, null, false);
  assert.equal(await h.message(), false);
  assert.ok(!h.pendingTypes().includes('edit'));
  await h.stop();
});

test('overlap, empty, file or cross-document steps reject before native edits', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send(file(p, 'source', 1));
  for (const kind of ['empty', 'blank', 'noop', 'overlap', 'mixed', 'file']) {
    send(h, kind, join(p.root, 'second.js'));
    assert.equal(await h.message(), false, kind);
  }
  for (const type of ['edit', 'workspaceEdit', 'workspaceEditSequence', 'resourceEdit']) {
    assert.ok(!h.pendingTypes().includes(type));
  }
  await h.stop();
});

test('a step outside of the text goes to its end', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send(file(p, 'source', 1));
  send(h, 'invalid');
  const { steps, ...request } = await next(h);
  assert.deepEqual(steps.map(step => step.text), ['firstsource', 'firstsourceoutside']);
  h.result(request, null, false);
  assert.equal(await h.message(), false);
  await h.stop();
});

test('sequence respects UTF-16, CRLF metadata and plain text snippet conversion', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.send(file(p, 'source', 1));
  send(h, 'eol');
  const eol = await next(h);
  assert.deepEqual(eol.steps.map(step => [step.text, step.crlf]), [
    ['ä😀\nsource', false], ['ä😀\r\nsource', true], ['ä😀!\r\nsource', true],
  ]);
  h.result(eol, null, false);
  assert.equal(await h.message(), false);
  send(h, 'snippet');
  const snippet = await next(h);
  assert.equal(snippet.steps[0].text, 'oksource');
  h.result(snippet);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('unopened files keep their disk snapshot and are never written by the host', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  send(h, 'closed', p.path);
  const batch = await next(h);
  assert.deepEqual(batch.target, { kind: 'file', path: p.path, original: 'source' });
  assert.deepEqual(batch.steps.map(s => s.text), ['asource', 'absource']);
  h.result(batch, null, false);
  assert.equal(await h.message(), false);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  await h.stop();
});

test('untitled models support background sequences and the shown editor uses the same grouped history', async t => {
  const h = await launch(t, project(t), fixture);
  send(h, 'draft');
  const open = await h.next('virtualDocument');
  assert.equal(open.text, 'xystart');
  assert.equal(open.draftHistory.text, 'start');
  assert.deepEqual(open.draftHistory.steps.map(s => s.text), ['xstart', 'xystart']);
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'draft', kind: 'virtual', uri: open.uri, title: open.title }] });
  h.result(open);
  assert.deepEqual(await h.message(), { ok: true, text: 'xystart', version: 3, shown: true });
  send(h, 'seed');
  const seed = await next(h);
  assert.deepEqual(seed.target, { kind: 'virtual', uri: open.uri, version: 3, model: open.model });
  h.result(seed);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('sequence and ordinary workspace undo metadata retain the upstream proposal gate', async t => {
  const p = project(t);
  const ext = mkdtempSync(join(p.dir, 'ungated-'));
  writeFileSync(join(ext, 'package.json'), JSON.stringify({
    publisher: 'test', name: 'ungated', version: '1.0.0', engines: { vscode: '^1.150.0' },
    main: 'check.cjs', activationEvents: ['onCommand:test.gate'],
  }));
  writeFileSync(join(ext, 'check.cjs'), `
    const v = require('vscode');
    exports.activate = () => v.commands.registerCommand('test.gate', async () => {
      const denied = [];
      for (const apply of [() => v.workspace.applyEditSequence([]),
        () => v.workspace.applyEdit(new v.WorkspaceEdit(), { undoStopAfter: false })]) {
        try { await apply(); denied.push(false); } catch (e) { denied.push(String(e).includes('workspaceEditUndoStops')); }
      }
      await v.window.showInformationMessage(JSON.stringify(denied));
    });`);
  const h = await launch(t, p, ext);
  h.command('test.gate');
  assert.deepEqual(await h.message(), [true, true]);
  await h.stop();
});
