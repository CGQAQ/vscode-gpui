import assert from 'node:assert/strict';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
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
  assert.equal(initial.palette['menus.enable'], 0xffffffff);
  assert.equal(initial.palette['menus.inspect'], 0);
  assert.equal(initial.palette['menus.action'], 0);
  assert.deepEqual(initial.editor.map(m => m.id), ['menus.inspect', 'menus.action']);
  assert.equal(initial.editor[1].enabled, 0);
  assert.equal(initial.editor[1].visible, 0xf000f);
  assert.equal(initial.title[0].id, 'menus.inspect');
  assert.equal(initial.bindings[0].key, process.platform === 'darwin' ? 'cmd-alt-e' : 'ctrl-alt-e');
  assert.equal(initial.bindings[1].key, process.platform === 'darwin' ? 'cmd-k cmd-7' : 'ctrl-k ctrl-7');
  assert.equal(initial.bindings[1].owner, 'gpui.test-menus');
  assert.equal(initial.bindings[1].when, 'editorTextFocus && !editorReadonly');
  assert.equal(initial.bindings[3].enabled, 0xc000c);
  await h.next('menus'); // snippets offer code actions
  h.command('menus.enable');
  await h.next('menus'); // languages set
  const active = await h.next('menus');
  assert.equal(await h.message(), 'menus enabled');
  assert.equal(active.palette['menus.enable'], 0);
  assert.equal(active.palette['menus.action'], 0xaaaaaaaa);
  assert.equal(active.editor[2].children[0].id, 'menus.clear');
  assert.equal(active.bindings[1].enabled, 0xa000a);
  assert.equal(active.bindings[2].enabled, 0xf000f00);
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

test('tab context scopes submenus and actions to inactive resources without activating them', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  assert.equal((await h.next('menus')).tab, true);
  h.send({ ...snapshot(p.root), path: p.path, languageId: 'javascript' });
  await h.next('menus');
  const path = join(p.root, 'inactive.txt');
  const tab = {
    kind: 'text', path, languageId: 'plaintext', pinned: true, preview: false, dirty: false,
    groupId: 2, groupCount: 2, editorIndex: 0, groupSize: 2,
  };
  async function menu(id, changes = {}) {
    h.send({ type: 'tabMenu', id, tab: { ...tab, ...changes } });
    const result = await h.next('tabMenu');
    assert.equal(result.id, id);
    return result.items;
  }
  const items = await menu(1);
  assert.equal(items[0].id, 'menus.inspect');
  assert.equal(items[1].title, 'Tab Tools');
  assert.equal(items[1].children[0].id, 'menus.tab');
  assert.ok(items[1].children[0].enabled);
  assert.equal((await menu(2, { dirty: true }))[1].children[0].enabled, 0);
  assert.equal((await menu(3, { pinned: false, preview: true }))[0].children[0].enabled, 0);
  assert.deepEqual(await menu(4, { pinned: false, editorIndex: 1 }), []);
  assert.deepEqual(await menu(5, { pinned: false, languageId: 'javascript' }), []);

  // Several tabs can be chosen.
  const chosen = async (id, changes) => (await menu(id, { pinned: false, languageId: 'javascript', ...changes })).map(item => item.id);
  assert.deepEqual(await chosen(6, { chosen: 1, chosenFiles: true }), []);
  assert.deepEqual(await chosen(7, { chosen: 2, chosenFiles: true }), ['menus.enable', 'menus.clear']);
  assert.deepEqual(await chosen(8, { chosen: 2, chosenFiles: false }), ['menus.clear']);
  assert.deepEqual(await chosen(9, { chosen: 3, chosenFiles: true }), ['menus.clear']);

  // A command may become disabled or hidden while the native menu is open.
  h.send({ type: 'tabCommand', command: 'menus.tab', tab: { ...tab, dirty: true } });
  h.send({ type: 'tabCommand', command: 'menus.tab', tab: { ...tab, editorIndex: 1 } });
  h.send({ type: 'tabCommand', command: 'menus.tab', tab });
  assert.deepEqual(await h.message(), { uri: path, group: 2, slot: 0, active: p.path });
  h.command('menus.action');
  assert.deepEqual(await h.message(), ['palette', 'exa']);
  await h.stop();
});

test('the Open Editors list has a menu of its own', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  assert.equal((await h.next('menus')).openEditors, true);
  h.send({ ...snapshot(p.root), path: p.path, languageId: 'javascript' });
  await h.next('menus');
  const path = join(p.root, 'inactive.txt');
  const tab = {
    kind: 'text', path, languageId: 'plaintext', pinned: false, preview: false, dirty: false,
    groupId: 1, groupCount: 1, editorIndex: 1, groupSize: 2,
  };
  const menu = async changes => {
    h.send({ type: 'tabMenu', id: 1, tab: { ...tab, ...changes }, list: true });
    return (await h.next('tabMenu')).items.map(item => item.id);
  };
  assert.deepEqual(await menu(), ['menus.tab']);
  assert.deepEqual(await menu({ dirty: true }), []);
  h.send({ type: 'tabCommand', command: 'menus.tab', tab });
  h.send({ type: 'tabCommand', command: 'menus.tab', tab: { ...tab, dirty: true }, list: true });
  h.send({ type: 'tabCommand', command: 'menus.tab', tab, list: true });
  assert.deepEqual(await h.message(), { uri: path, group: 1, slot: 1, active: p.path });
  h.command('menus.action');
  assert.deepEqual(await h.message(), ['palette', 'exa']);
  await h.stop();
});

test('the changes of many files and a merge have buttons and keys of their own', async t => {
  const p = project(t), dir = join(p.root, 'lists');
  mkdirSync(dir);
  const list = 'activeEditor == multiDiffEditor && inMultiDiffEditor && resourceScheme == mem';
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'lists', version: '1.0.0', engines: { vscode: '^1.100.0' }, main: './main.cjs', activationEvents: ['*'],
    contributes: {
      commands: ['list', 'side', 'merge'].map(id => ({ command: 'lists.' + id, title: id })),
      menus: { 'editor/title': [
        { command: 'lists.list', when: list + ' && !editorFocus', group: 'navigation' },
        { command: 'lists.side', when: 'isInDiffRightEditor', group: 'navigation' },
        { command: 'lists.merge', when: 'activeEditor == mergeEditor && resourceExtname == .txt && resourceLangId == plaintext', group: 'navigation' },
      ] },
      keybindings: [
        { command: 'lists.list', key: 'ctrl+alt+l', when: list + ' && isInDiffEditor && editorTextFocus' },
        { command: 'lists.merge', key: 'ctrl+alt+m', when: 'activeEditor == mergeEditor && editorTextFocus' },
      ],
    },
  }));
  writeFileSync(join(dir, 'main.cjs'), `const { commands, window } = require('vscode');
    exports.activate = () => { for (const id of ['list', 'side', 'merge'])
      commands.registerCommand('lists.' + id, uri => window.showInformationMessage(JSON.stringify([id, uri.toString(true)]))); };`);
  const h = await launch(t, p, dir), address = 'code-gpui-changes:4';
  const menus = async fits => {
    for (;;) { const found = await h.next('menus'); if (fits(found)) return found; }
  };
  // The window answers for the kind of the editor.
  const key = (found, command) => found.bindings.find(binding => binding.id === command)?.open?.[0][0] ?? 0;
  const tab = { groupId: 1, editorIndex: 0, title: 'One' };
  h.send({ type: 'multiDiffList', version: 7, files: [] });
  h.send({ type: 'tabs', active: 0, tabs: [{ ...tab, id: 'changes:4', kind: 'changes', address, source: 'mem:/list', listVersion: 7 }] });
  const shown = await menus(({ title }) => title.length);
  assert.deepEqual([shown.diffUri, shown.path], [address, undefined]);
  assert.deepEqual(shown.title.map(item => item.id), ['lists.list']);
  // The key works in the texts, on each side.
  assert.equal(key(shown, 'lists.list'), 0xf000f);
  h.send({ type: 'editorTitleCommand', command: 'lists.list', resourceUri: address, groupId: 1, mask: 1 });
  assert.deepEqual(await h.message(), ['list', 'mem:/list']);

  const side = 'code-gpui-merge:1', result = pathToFileURL(join(p.root, 'both.txt')).href;
  h.send({ type: 'tabs', active: 0, tabs: [{ ...tab, id: 'doc', kind: 'text', languageId: 'plaintext', merge: [side, side, side, result] }] });
  const merged = await menus(({ title }) => title[0]?.id === 'lists.merge');
  assert.deepEqual([merged.path, merged.diffUri], [undefined, undefined]);
  h.send({ type: 'editorTitleCommand', command: 'lists.merge', groupId: 1, mask: 1 });
  assert.deepEqual(await h.message(), ['merge', result]);
  assert.notEqual(key(merged, 'lists.merge'), 0);
  assert.equal(key(merged, 'lists.list'), 0);
  await h.stop();
});

test('tab context uses the actual custom, untitled, virtual and modified diff URIs', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const cases = [
    [{ kind: 'custom', path: p.path, viewType: 'fixture.custom' }, p.path],
    [{ kind: 'text', title: 'Untitled-1' }, 'untitled:Untitled-1'],
    [{ kind: 'virtual', uri: 'sample:/view.php' }, 'sample:/view.php'],
    [{ kind: 'diff', original: 'sample:/old', modified: 'sample:/new' }, 'sample:/new'],
    [{ kind: 'searchEditor', text: 'search-editor:#1' }, 'search-editor:#1'],
    [{ kind: 'searchEditor', path: p.path, text: 'search-editor:#2' }, p.path],
  ];
  for (const [data, uri] of cases) {
    const tab = { ...data, groupId: 1, groupCount: 1, editorIndex: 1, groupSize: 2, dirty: false };
    h.send({ type: 'tabMenu', id: 1, tab });
    assert.deepEqual((await h.next('tabMenu')).items.map(item => item.id), ['menus.tab']);
    h.send({ type: 'tabCommand', command: 'menus.tab', tab });
    assert.deepEqual(await h.message(), { uri, group: 1, slot: 1 });
  }
  await h.stop();
});
