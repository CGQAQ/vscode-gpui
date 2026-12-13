import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch, fileUri } from './helpers.mjs';

test('source control observers track hidden documents and expose half-open and legacy change ranges', async t => {
  const p = project(t);
  const path = join(p.root, 'notes.txt');
  const h = await launch(t, p, resolve('test/scm-diff-fixture'), resolve('test/scm-info-fixture'));
  const edit = (text, version, active = true) => h.send({ type: 'document', path,
    version, languageId: 'plaintext', text, active, dirty: true });
  const until = async matches => {
    for (;;) {
      const message = await h.message();
      if (matches(message)) return message;
    }
  };
  const lines = async () => {
    h.command('fixture.lineChanges');
    return (await until(m => m.kind === 'lines')).lines;
  };
  edit('Working Tree content\nnew\n', 1);
  h.send({ type: 'scm', op: 'open' });
  const observer = await until(m => m.info?.version === 1);
  assert.deepEqual(observer.info, { original: 'Working Tree', version: 1, stale: false, changes: [[2, 2, 2, 3]] });
  const editor = await until(m => m.kind === 'editor' && m.entries?.length === 2);
  assert.ok(editor.matches);
  assert.deepEqual(editor.entries.map(e => e.original), ['Working Tree', 'Staged']);
  assert.deepEqual(await lines(), [{ originalStartLineNumber: 1, originalEndLineNumber: 0,
    modifiedStartLineNumber: 2, modifiedEndLineNumber: 2 }]);
  edit('obsolete\n', 2);
  edit('changed\n', 3);
  const newer = await until(m => m.info?.version === 3);
  assert.equal(newer.stale, true);
  assert.deepEqual(newer.info.changes, [[1, 2, 1, 2]]);
  h.send({ type: 'blur' });
  edit('Working Tree content\n', 4, false);
  const hidden = await until(m => m.info?.version === 4);
  assert.deepEqual(hidden.info.changes, []);
  h.command('compare.dispose');
  await until(m => m.kind === 'observed' && !m.info);
  await h.stop();
});

test('split text editors share comparisons with the gutter and keep independent diff notifications', async t => {
  const p = project(t);
  const path = join(p.root, 'notes.txt');
  const h = await launch(t, p, resolve('test/scm-diff-fixture'), resolve('test/scm-info-fixture'));
  const layout = (...ids) => h.send({ type: 'tabs', active: ids.length - 1,
    tabs: ids.map(id => ({ id, path, kind: 'text', title: 'notes.txt' })),
    groups: ids.map((_, i) => ({ id: i + 1, active: i, indices: [i] })) });
  const edit = version => h.send({ type: 'document', path, version, active: true,
    text: 'Working Tree content\nchange ' + version + '\n', languageId: 'plaintext', dirty: true });
  let disposed = false;
  const next = async kind => {
    for (;;) {
      const event = await h.message();
      if (disposed) assert.notEqual(event.kind, 'observed');
      if (event.kind === kind) return event;
    }
  };
  const editor = async version => {
    const event = await next('editor');
    assert.deepEqual(event.entries.map(e => [e.original, e.version]), [['Working Tree', version], ['Staged', version]]);
    assert.deepEqual(event.entries[0].changes, [[2, 2, 2, 3]]);
    return event.column;
  };
  edit(1);
  layout('left', 'right');
  h.send({ type: 'scm', op: 'open' });
  while (!(await h.next('scm')).provider.groups.length) {}
  h.send({ type: 'scmGutter', path, version: 1, session: 1 });
  assert.deepEqual((await h.next('scmGutter')).ranges, [[2, 2, 2, 3]]);
  assert.deepEqual([await editor(1), await editor(1)].sort(), [1, 2]);
  h.command('fixture.lineChanges');
  assert.equal((await next('lines')).lines[0].modifiedStartLineNumber, 2);

  // Recreating a view on the same revision reuses the completed comparison.
  layout('left');
  layout('left', 'right');
  assert.equal(await editor(1), 2);
  h.command('compare.reads');
  assert.deepEqual((await next('reads')).reads, { 'Working Tree': 1, Staged: 1 });

  h.command('fixture.stopObserving');
  await next('disposed');
  disposed = true;

  // Removing the original view moves the remaining editor to column 1.
  layout('right');
  edit(2);
  assert.equal(await editor(2), 1);
  h.command('compare.reads');
  assert.deepEqual((await next('reads')).reads, { 'Working Tree': 2, Staged: 2 });
  await h.stop();
});

test('diff commands read line changes from a virtual diff editor without a local file', async t => {
  const h = await launch(t, project(t), resolve('test/diff-fixture'), resolve('test/scm-info-fixture'));
  h.send({ type: 'scm', op: 'open' });
  h.command('test.diff');
  const request = await h.next('diff');
  const { title, original, modified } = request;
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'review', kind: 'diff', title, original, modified }] });
  h.result(request);
  let event;
  do { event = await h.message(); } while (event.kind !== 'editor');
  assert.deepEqual(event.entries[0].changes, [[2, 3, 2, 3]]);
  h.command('fixture.lineChanges');
  const response = await h.message();
  assert.deepEqual(response.lines, [{ originalStartLineNumber: 2, originalEndLineNumber: 2,
    modifiedStartLineNumber: 2, modifiedEndLineNumber: 2 }]);
  await h.stop();
});

test('a diff that reuses a local document keeps its own change ranges beside the text editor', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/diff-fixture'), resolve('test/scm-info-fixture'));
  h.send({ type: 'document', path: p.path, active: true, text: 'line one\nchanged\n', version: 2, languageId: 'javascript', dirty: true });
  h.send({ type: 'scm', op: 'open' });
  h.send({ type: 'command', id: 'test.diff', args: [null, fileUri(p.path)] });
  const { title, original, modified, requestId } = await h.next('diff');
  const tabs = [
    { id: 'source', kind: 'text', path: p.path, title: 'test.js' },
    { id: 'diff', kind: 'diff', title, original, modified },
  ];
  h.send({ type: 'tabs', active: 1, tabs, groups: tabs.map((_, i) => ({ id: i + 1, active: i, indices: [i] })) });
  h.result({ requestId });
  let event;
  do { event = await h.message(); } while (event.kind !== 'editor' || !event.entries?.length);
  assert.deepEqual(event.entries[0].changes, [[2, 3, 2, 3]]);
  h.command('fixture.lineChanges');
  do { event = await h.message(); } while (event.kind !== 'lines');
  assert.equal(event.lines[0].modifiedStartLineNumber, 2);
  h.send({ type: 'tabs', active: 0, tabs: tabs.slice(0, 1), groups: [{ id: 1, active: 0, indices: [0] }] });
  h.command('fixture.lineChanges');
  do { event = await h.message(); } while (event.kind !== 'lines');
  assert.deepEqual(event.lines, []);
  await h.stop();
});
