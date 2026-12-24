import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const activate = () => {
  const v = require('vscode');
  v.commands.registerCommand('rows.about', (id, more) => {
    const location = more.location instanceof v.Uri ? more.location.toString() : more.location;
    v.window.showInformationMessage(JSON.stringify([id, { ...more, location }]));
  });
};

const place = 'extension/context';

test('extensions have entries in the menu of an extension', async t => {
  const p = project(t), extension = join(p.dir, 'rows');
  mkdirSync(extension);
  writeFileSync(join(extension, 'package.json'), JSON.stringify({
    publisher: 'gpui', name: 'rows', version: '1.0.0', engines: { vscode: '^1.80.0' }, main: './extension.cjs', activationEvents: ['*'],
    contributes: {
      commands: [{ command: 'rows.about', title: 'About' }, { command: 'rows.never', title: 'Never', enablement: 'extension == a.b' }],
      menus: { [place]: [
        { command: 'rows.about', when: 'extensionStatus == installed && extensionHasCommands && !isBuiltinExtension' },
        { command: 'rows.never', when: "extension == 'some.one' && extensionHasGalleryLink" },
      ] },
    },
  }));
  writeFileSync(join(extension, 'extension.cjs'), 'exports.activate = ' + activate);
  const h = await launch(t, p, extension);
  // The window asks only for places that somebody uses.
  while ((await h.next('rowMenus')).place !== place);
  const mine = { id: 'gpui.rows', version: '1.0.0', contributes: ['commands', 'menus'], known: { extensionStatus: 'installed', isBuiltinExtension: false } };
  const ask = async target => {
    h.send({ type: 'rowMenu', id: 5, place, target });
    const { id, items } = await h.next('rowMenu');
    assert.equal(id, 5);
    return items.map(item => [item.id, item.enabled & 1]);
  };
  assert.deepEqual(await ask(mine), [['rows.about', 1]]);
  assert.deepEqual(await ask({ ...mine, contributes: [] }), []);
  const other = { id: 'some.one', version: '2.0.0', link: 'https://open-vsx.org/extension/some/one', known: { extensionStatus: 'uninstalled' } };
  assert.deepEqual(await ask(other), [['rows.never', 0]]);

  h.send({ type: 'rowCommand', place, command: 'rows.about', target: mine });
  assert.deepEqual(await h.message(), ['gpui.rows', { id: 'gpui.rows', version: '1.0.0', location: fileUri(extension) }]);
  await h.stop();
});
