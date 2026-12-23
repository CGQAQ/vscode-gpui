import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const view = 'imagePreview.previewEditor';

test('native code shows pictures, unless the user or an extension wants another editor', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'pictures', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
    contributes: { customEditors: [
      { viewType: 'own.view', displayName: 'Own', selector: [{ filenamePattern: '*.own.png' }] },
      { viewType: 'other.view', displayName: 'Other', selector: [{ filenamePattern: '*.png' }], priority: 'option' },
    ] },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, Uri, window, workspace } = require('vscode');
    exports.activate = context => {
      for (const id of ['own.view', 'other.view']) {
        context.subscriptions.push(window.registerCustomEditorProvider(id, {
          openCustomDocument: uri => ({ uri, dispose() {} }),
          resolveCustomEditor(document, panel) { panel.webview.html = id; },
        }));
      }
      context.subscriptions.push(commands.registerCommand('test.openWith', path =>
        commands.executeCommand('vscode.openWith', Uri.file(path), '${view}')));
      window.showInformationMessage(JSON.stringify(workspace.getConfiguration().inspect('workbench.editorAssociations').defaultValue));
    };
  `);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), {});
  const file = name => {
    const path = join(p.root, name);
    writeFileSync(path, Buffer.from([0, 1]));
    return { type: 'openEditor', path, readError: 'A picture' };
  };
  // An optional editor of an extension does not take the file.
  const photo = file('photo.png');
  h.send({ ...photo, auto: true });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: photo.path });

  // All editors for a picture can be chosen.
  h.send({ ...photo, pick: true });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Other', 'Image Preview', 'Text Editor']);
  h.result(pick, 1);
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: photo.path, view });
  h.send({ type: 'command', id: 'test.openWith', args: [photo.path] });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: photo.path, view });

  // The settings come before the usual editor, if they name one that exists.
  h.send({ ...photo, auto: true, wanted: 'gone.view' });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: photo.path });
  const own = file('photo.own.png');
  h.send({ ...own, auto: true, wanted: 'default' });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: own.path });
  h.send({ ...photo, auto: true, wanted: 'other.view' });
  assert.equal((await h.next('panel')).viewType, 'other.view');
  h.send({ ...own, auto: true });
  assert.equal((await h.next('panel')).viewType, 'own.view');
  await h.stop();
});
