import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { pickWorkspaceFolder } from '../src/workspace-pick.mjs';
import { launch, project } from './helpers.mjs';

function fixture(t, p) {
  return launch(t, p, resolve('test/quick-input-fixture'));
}

test('Workspace folder pick preserves custom labels, folder identity, order and options across duplicate names', async t => {
  const p = project(t);
  const child = join(p.root, 'nested #2');
  const other = join(p.dir, 'lib');
  mkdirSync(child);
  mkdirSync(other);
  const roots = [{ name: 'App', path: p.root }, { name: 'Library', path: other }, { name: 'Library', path: child }];
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(roots) };
  const h = await fixture(t, p);
  h.send({ type: 'command', id: 'quick.testFolder', args: [{ placeHolder: 'Pick a project', ignoreFocusOut: true }] });
  const pick = await h.next('pick');
  assert.equal(pick.placeholder, 'Pick a project');
  assert.deepEqual(pick.options, { active: 0, ignoreFocusOut: true, matchDescription: true });
  assert.deepEqual(pick.items, [
    { handle: 0, label: 'App', description: dirname(p.root) },
    { handle: 1, label: 'Library', description: other },
    { handle: 2, label: 'Library', description: child },
  ]);
  h.result(pick, 2);
  assert.deepEqual(await h.message(), { ...roots[2], index: 2, same: true });
  await h.stop();
});

test('A single workspace folder still prompts. Cancellation, invalid handles and late replies cannot pick a folder', async t => {
  const p = project(t);
  const h = await fixture(t, p);
  let previous;
  for (const [ok, value] of [[false, 0], [true, 1], [true, '0'], [true, -1], [true, 0]]) {
    h.command('quick.testFolder');
    const pick = await h.next('pick');
    assert.equal(pick.placeholder, 'Select workspace folder');
    assert.equal(pick.options.ignoreFocusOut, false);
    assert.deepEqual(pick.items, [{ handle: 0, label: 'project', description: p.dir }]);
    if (previous) h.result(previous, 0);
    h.result(pick, value, ok);
    assert.deepEqual(await h.message(), ok && value === 0 ? { name: 'project', path: p.root, index: 0, same: true } : null);
    previous = pick;
  }
  await h.stop();
});

test('No folders skip the picker and a removed folder cannot resolve to its replacement', async () => {
  const layout = { folders: [] };
  assert.equal(await pickWorkspaceFolder(layout, assert.fail), undefined);
  const folder = name => ({ name, uri: { fsPath: name } });
  layout.folders.push(folder('one'), folder('two'));
  const result = await pickWorkspaceFolder(layout, async () => {
    layout.folders.shift();
    return { ok: true, value: 0 };
  });
  assert.equal(result, undefined);
  const reordered = await pickWorkspaceFolder(layout, async () => {
    layout.folders.unshift(folder('three'));
    return { ok: true, value: 0 };
  });
  assert.equal(reordered, layout.folders[1]);
});
