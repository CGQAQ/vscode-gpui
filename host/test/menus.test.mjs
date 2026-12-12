import assert from 'node:assert/strict';
import { resolve, join } from 'node:path';
import { mkdirSync, writeFileSync } from 'node:fs';
import test from 'node:test';
import { project, launch } from './helpers.mjs';

const fixture = resolve('test/menus-fixture');
function snapshot(root) {
  return {
    type: 'document', path: join(root, 'notes.txt'), version: 1, languageId: 'plaintext',
    text: 'example', dirty: false, active: true, anchor: { line: 0, character: 0 },
    activePosition: { line: 0, character: 3 },
  };
}

test('menu conditions use platform keys, config, editor state and live setContext values', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const empty = await h.next('menus');
  assert.equal(empty.palette['menus.enable'], 0);
  const doc = snapshot(p.root);
  h.send(doc);
  const initial = await h.next('menus');
  assert.equal(initial.path, doc.path);
  assert.equal(initial.palette['menus.enable'], 0xffff);
  assert.equal(initial.palette['menus.inspect'], 0);
  assert.equal(initial.palette['menus.action'], 0);
  assert.deepEqual(initial.editor.map(m => m.id), ['menus.inspect', 'menus.action']);
  assert.equal(initial.editor[1].enabled, 0);
  assert.equal(initial.editor[1].visible, 0xf);
  assert.equal(initial.title[0].id, 'menus.inspect');
  assert.equal(initial.bindings[0].key, process.platform === 'darwin' ? 'cmd-alt-e' : 'ctrl-alt-e');
  assert.equal(initial.bindings[1].key, process.platform === 'darwin' ? 'cmd-k cmd-7' : 'ctrl-k ctrl-7');
  assert.equal(initial.bindings[3].enabled, 0xc);
  h.command('menus.enable');
  await h.next('menus'); // languages set
  const active = await h.next('menus');
  assert.equal(await h.message(), 'menus enabled');
  assert.equal(active.palette['menus.enable'], 0);
  assert.equal(active.palette['menus.action'], 0xaaaa);
  assert.equal(active.editor[2].children[0].id, 'menus.clear');
  assert.equal(active.bindings[1].enabled, 0xa);
  assert.equal(active.bindings[2].enabled, 0xf00);
  h.send({ type: 'command', id: 'menus.action', args: [active.bindings[1].args] });
  assert.deepEqual(await h.message(), ['chord', 'exa']);
  h.send({ type: 'command', id: 'menus.inspect', resource: doc.path });
  assert.equal(await h.message(), doc.path);
  h.command('menus.clear');
  const cleared = await h.next('menus');
  assert.equal(cleared.palette['menus.action'], 0);
  assert.equal(await h.message(), 'menus cleared');
  h.send({ type: 'blur' });
  assert.equal((await h.next('menus')).editor.length, 0);
  await h.stop();
});

test('workspace settings override manifest defaults for menu conditions', async t => {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), '{"fixture.enabled":false}');
  const h = await launch(t, p, fixture);
  await h.next('menus');
  h.send(snapshot(p.root));
  assert.deepEqual((await h.next('menus')).editor.map(m => m.id), ['menus.inspect']);
  await h.stop();
});

test('Explorer context targets the clicked file, folder or root without changing the active editor', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  await h.next('menus');
  h.send(snapshot(p.root));
  assert.equal((await h.next('menus')).explorer, true);
  for (const [id, path, folder, command] of [
    [1, p.path, false, 'menus.inspect'],
    [2, p.dir, true, 'menus.clear'],
    [3, p.root, true, 'menus.enable'],
  ]) {
    h.send({ type: 'explorerMenu', id, path, folder, root: path === p.root, languageId: folder ? null : 'javascript' });
    const menu = await h.next('explorerMenu');
    assert.equal(menu.id, id);
    assert.deepEqual(menu.items.map(item => item.id), [command]);
    if (!folder) {
      h.send({ type: 'command', id: command, resource: path });
      assert.equal(await h.message(), p.path);
    }
  }
  h.command('menus.action');
  assert.deepEqual(await h.message(), ['palette', 'exa']);
  await h.stop();
});
