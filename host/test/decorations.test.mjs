import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { launch, project } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/decorations-fixture'));
  const doc = {
    type: 'document', languageId: 'javascript', path: p.path, version: 3,
    text: '😀ab\r\nb\r\nc', active: true, dirty: true,
  };
  h.send(doc);
  const run = action => h.send({ type: 'command', id: 'decorations.test', args: [action] });
  const next = async () => (await h.next('decorations')).update;
  run('line');
  const line = await next();
  const emphasis = await next();
  return { h, doc, run, next, line, emphasis };
}

test('styles are registered once and only supported colors and markers cross the bridge', async t => {
  const { h, doc, run, next, line, emphasis } = await fixture(t);
  assert.equal(line.kind, 'register');
  assert.equal(line.whole, true);
  assert.equal(line.dark.gutter, true);
  assert.equal(line.dark.overview, '#33aabbff');
  assert.equal(line.dark.background, '#1e784033');
  assert.equal(line.light.background, 'diffEditor.insertedLineBackground');
  assert.deepEqual([line.dark.before, line.light.before, line.dark.after], ['note', 'note', undefined]);
  assert.equal(emphasis.kind, 'register');
  assert.equal(emphasis.dark.foreground, '#ff0000ff');
  assert.equal(emphasis.light.foreground, '#123456ff');
  assert.equal(emphasis.dark.underline && emphasis.dark.wavy && emphasis.dark.bold, true);
  assert.equal(emphasis.dark.background, undefined);
  assert.notEqual(emphasis.key, line.key);
  const base = { kind: 'set', path: doc.path, version: 3 };
  assert.deepEqual(await next(), { ...base, key: line.key, ranges: [[1, 0, 1, 0], [2, 0, 2, 1]] });
  run('rich');
  const rich = await next();
  assert.deepEqual(rich, { ...base, key: emphasis.key, ranges: [[0, 2, 0, 4]],
    notes: [[0, { dark: { after: '    two lines' }, light: { after: 'light' } }]] });
  assert.doesNotMatch(JSON.stringify([line, emphasis, rich]), /invalid\.example|unsupported/);
  run('replace');
  assert.deepEqual(await next(), { ...base, key: emphasis.key, ranges: [[2, 0, 2, 1]] });
  run('empty');
  assert.deepEqual(await next(), { ...base, key: emphasis.key, ranges: [] });
  run('dispose');
  assert.deepEqual(await next(), { kind: 'dispose', key: line.key });
  await h.stop();
});

test('switching editors and closing files clear marks while preserving registered styles', async t => {
  const { h, doc, run, next, line } = await fixture(t);
  assert.equal((await next()).key, line.key);
  const other = { ...doc, version: 6, path: doc.path + '.other' };
  h.send(other);
  assert.deepEqual(await next(), { kind: 'clear', path: doc.path });
  run('line');
  assert.deepEqual(await next(), {
    kind: 'set', key: line.key, path: other.path, version: other.version,
    ranges: [[1, 0, 1, 0], [2, 0, 2, 1]],
  });
  h.send({ type: 'close', path: other.path });
  assert.deepEqual(await next(), { kind: 'clear', path: other.path });
  await h.stop();
});

test('marks from the document change listener target the updated editor version', async t => {
  const { h, doc, run, next, line } = await fixture(t);
  assert.equal((await next()).version, 3);
  run('listen');
  assert.equal(await h.message(), true);
  h.send({ ...doc, version: 4, text: 'new prefix ' + doc.text });
  assert.deepEqual(await next(), {
    kind: 'set', key: line.key, path: doc.path, version: 4, ranges: [[0, 0, 0, 0]],
  });
  await h.stop();
});
