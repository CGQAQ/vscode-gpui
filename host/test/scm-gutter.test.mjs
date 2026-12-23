import assert from 'node:assert/strict';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

test('gutter, diff information command and observers share a version and replace stale hunks', async t => {
  const p = project(t);
  const path = join(p.root, 'notes.txt');
  const h = await launch(t, p, resolve('test/scm-diff-fixture'), resolve('test/scm-info-fixture'));
  const edit = (version, text) => h.send({ type: 'document', path, version, text, languageId: 'plaintext',
    active: true, dirty: true });
  const watch = (session, version) => h.send({ type: 'scmGutter', path, session, version });
  const info = async kind => {
    for (;;) {
      const message = await h.message();
      if (message.kind === kind) return message;
    }
  };
  edit(1, 'Working Tree content\nadded\n');
  h.send({ type: 'scm', op: 'open' });
  while (!(await h.next('scm')).provider.groups.length) {}
  watch(1, 1);
  h.command('fixture.lineChanges');
  const added = await h.next('scmGutter');
  assert.equal(added.session, 1);
  assert.deepEqual(added.ranges, [[2, 2, 2, 3]]);
  assert.equal(added.label, 'Working Tree');
  assert.equal(added.original, 'Working Tree content\n');
  watch(2, 1);
  const again = await h.next('scmGutter');
  assert.equal(again.session, 2);
  assert.equal(again.original, undefined); // The native side has it already.
  h.command('compare.reads');
  assert.deepEqual((await info('reads')).reads, { 'Working Tree': 1, Staged: 1 });
  edit(2, 'ignored\n');
  watch(3, 2);
  edit(3, 'updated\n');
  watch(4, 3);
  watch(3); // Late disposal of an older generation.
  const changed = await h.next('scmGutter');
  assert.equal(changed.session, 4);
  assert.deepEqual(changed.ranges, [[1, 2, 1, 2]]);
  edit(4, 'Working Tree content\n');
  watch(5, 4);
  assert.deepEqual((await h.next('scmGutter')).ranges, []);
  edit(5, '  Working Tree content\t\nadded\n');
  watch(6, 5);
  assert.deepEqual((await h.next('scmGutter')).ranges, [[1, 2, 1, 3]]);
  h.send({ type: 'scmGutter', path, session: 7, version: 5, ignoreTrimWhitespace: true, fresh: true });
  const trimmed = await h.next('scmGutter');
  assert.deepEqual(trimmed.ranges, [[2, 2, 2, 3]]);
  assert.equal(trimmed.original, 'Working Tree content\n');
  h.command('compare.dispose');
  let cleared;
  do { cleared = await h.next('scmGutter'); } while (cleared.ranges !== null);
  assert.equal(cleared.session, 7);
  h.command('workbench.action.editor.previousChange');
  assert.equal((await h.next('navigateScmChange')).previous, true);
  await h.stop();
});
