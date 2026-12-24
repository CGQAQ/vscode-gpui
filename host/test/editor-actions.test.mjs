import assert from 'node:assert/strict';
import { resolve, join } from 'node:path';
import { writeFileSync } from 'node:fs';
import test from 'node:test';
import { project, launch } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/editor-actions-fixture'));
  assert.deepEqual((await h.next('menus')).title, []);
  const resource = join(p.root, 'notes.txt');
  const doc = { type: 'document', path: resource, active: true, version: 1, languageId: 'plaintext', text: 'sample' };
  h.send(doc);
  const click = (name, mask = 1, changes) => h.send({
    type: 'editorTitleCommand', command: 'actions.' + name, groupId: 2, resource, mask, ...changes,
  });
  const { title } = await h.next('menus');
  await h.next('menus'); // snippets offer code actions
  return { h, p, doc, title, click };
}

test('local editor title keeps navigation order, short labels, product icon IDs and nested conditions', async t => {
  const { h, title, click } = await fixture(t);
  assert.deepEqual(title.map(e => e.id), ['actions.inspect', 'actions.plain', 'actions.selection', 'actions.other']);
  assert.deepEqual(h.ready.icons.find(item => item.id === 'actions.art'), {
    id: 'actions.art', root: 0, light: 'light.svg', dark: 'dark.svg',
  });
  assert.equal(title[0].title, 'Inspect');
  assert.equal(title[0].iconId, 'actions-inspect');
  assert.equal(title[0].icon.length, 1);
  assert.equal(title[1].icon, undefined);
  assert.equal(title[2].iconId, 'selection');
  assert.equal(title[2].enabled, 0xaaaaaaaa);
  assert.equal(title[3].group, 'tools');
  click('selection');
  click('inspect');
  assert.deepEqual(await h.message(), ['inspect', 'notes.txt', 2]);
  click('selection', 2);
  assert.deepEqual(await h.message(), ['selection', 'notes.txt', 2]);
  h.command('actions.enable');
  const tools = (await h.next('menus')).title[3];
  assert.equal(tools.title, 'Tools');
  assert.equal(tools.iconId, 'tools');
  assert.equal(tools.children.find(item => item.id === 'actions.dirty').visible, 0xcccccccc);
  click('dirty');
  click('dirty', 4);
  assert.deepEqual(await h.message(), ['dirty', 'notes.txt', 2]);
  await h.stop();
});

test('groups without the keyboard have the actions of their own editor', async t => {
  const { h, p } = await fixture(t);
  const tab = { id: 'text:7', kind: 'text', path: join(p.root, 'other.txt'), title: 'other.txt', languageId: 'plaintext',
    groupId: 1, editorIndex: 0, groupCount: 2, groupSize: 1, pinned: false, preview: false, dirty: false };
  h.send({ type: 'groupTitles', tabs: [tab] });
  const { title, groups } = await h.next('menus');
  assert.equal(groups.length, 1);
  assert.equal(groups[0].tab, tab.id);
  assert.deepEqual(groups[0].items.map(item => item.id), title.map(item => item.id));
  // Its text has no selection, whatever the active editor has.
  assert.equal(groups[0].items.find(item => item.id === 'actions.selection').enabled, 0);
  const press = command => h.send({ type: 'groupTitleCommand', command: 'actions.' + command, tab });
  press('selection');
  press('inspect');
  assert.deepEqual(await h.message(), ['inspect', 'other.txt', 1]);
  h.send({ type: 'groupTitles', tabs: [] });
  assert.deepEqual((await h.next('menus')).groups, []);
  await h.stop();
});

test('editor title callbacks recheck enablement, selection masks and active resource before dispatch', async t => {
  const { h, p, doc, click } = await fixture(t);
  h.command('actions.hide');
  const { title } = await h.next('menus');
  assert.ok(!title.some(item => item.id === 'actions.inspect'));
  assert.equal(title.find(item => item.id === 'actions.selection').enabled, 0);
  click('inspect');
  click('selection', 2);
  click('other', 3); // invalid union of focus states
  click('other', 1, { groupId: 0 });
  click('plain');
  assert.deepEqual(await h.message(), ['plain', 'notes.txt', 2]);
  h.send({ ...doc, path: p.path, languageId: 'javascript' });
  await h.next('menus');
  click('plain');
  click('other', 1, { resource: p.path });
  assert.deepEqual(await h.message(), ['other', 'test.js', 2]);
  await h.stop();
});

test('lazy command activation can hide a pending editor action', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'lazy-action', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'action.cjs',
    contributes: {
      commands: [{ command: 'lazy.run', title: 'Run', icon: '$(play)' }],
      menus: { 'editor/title': [{ command: 'lazy.run', group: 'navigation', when: '!lazy.hidden' }] },
    },
  }));
  writeFileSync(join(p.dir, 'action.cjs'), `
    const v = require('vscode');
    exports.activate = async () => {
      v.commands.registerCommand('lazy.run', () => v.window.showInformationMessage('"unexpected"'));
      v.commands.registerCommand('lazy.done', () => v.window.showInformationMessage('"done"'));
      await v.commands.executeCommand('setContext', 'lazy.hidden', true);
    };`);
  const h = await launch(t, p, p.dir);
  await h.next('menus');
  h.send({ type: 'document', path: p.path, active: true, version: 1, languageId: 'javascript', text: 'sample' });
  assert.equal((await h.next('menus')).title[0].id, 'lazy.run');
  await h.next('menus'); // snippets offer code actions
  h.send({ type: 'editorTitleCommand', command: 'lazy.run', groupId: 1, mask: 1, resource: p.path });
  assert.deepEqual((await h.next('menus')).title, []);
  h.command('lazy.done');
  assert.equal(await h.message(), 'done');
  await h.stop();
});

test('the header above the editors has a menu of its own, with its conditions', async t => {
  const p = project(t);
  const command = (name, icon) => ({ command: 'above.' + name, title: name, icon });
  const item = (name, when) => ({ command: 'above.' + name, group: 'navigation', when });
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'above', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'above.cjs',
    contributes: {
      commands: [command('here', '$(play)'), command('both', '$(book)'), command('never', '$(book)')],
      menus: {
        'editor/title': [item('both', '!editorPartModal'), item('never', 'editorPartModal')],
        'modalEditor/editorTitle': [
          item('here', 'editorPartModal && resourceExtname == .js'), item('never', '!editorPartModalVisible'),
        ],
      },
    },
  }));
  writeFileSync(join(p.dir, 'above.cjs'), `
    const v = require('vscode');
    exports.activate = () => {
      const settings = v.workspace.getConfiguration();
      v.commands.registerCommand('above.here', (uri, context) => v.window.showInformationMessage(JSON.stringify([
        v.workspace.asRelativePath(uri), context.groupId, settings.get('workbench.editor.useModal'),
        settings.get('extensions.allowOpenInModalEditor'),
      ])));
      v.commands.registerCommand('above.commands', async () => {
        const all = await v.commands.getCommands(true);
        v.window.showInformationMessage(JSON.stringify(all.filter(id => /ModalEditor/.test(id)).sort()));
      });
    };`);
  const h = await launch(t, p, p.dir);
  await h.next('menus');
  h.send({ type: 'document', path: p.path, active: true, version: 1, languageId: 'javascript', text: 'sample' });
  const { title, modal } = await h.next('menus');
  assert.deepEqual([title, modal].map(items => items.map(item => item.id)), [['above.both'], ['above.here']]);
  const click = name => h.send({
    type: 'editorTitleCommand', command: 'above.' + name, groupId: 2, mask: 1, resource: p.path,
  });
  click('never');
  click('here');
  assert.deepEqual(await h.message(), ['test.js', 2, 'some', false]);
  h.command('above.commands');
  assert.deepEqual(await h.message(), [
    'closeModalEditor', 'moveModalEditorToMain', 'moveModalEditorToWindow', 'navigateModalEditorNext',
    'navigateModalEditorPrevious', 'toggleModalEditorMaximized',
  ].map(name => 'workbench.action.' + name));
  await h.stop();
});
