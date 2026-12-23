import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const extension = resolve('../examples/custom-editors');

test('files that are no text get an editor, or native code shows them', async t => {
  const p = project(t);
  const h = await launch(t, p, extension);
  const file = name => {
    const path = join(p.root, name);
    writeFileSync(path, Buffer.from([0, 1]));
    return { type: 'openEditor', path, readError: 'Binary' };
  };
  // Nothing opens such files, so the editor explains what is wrong.
  const photo = file('photo.raw');
  h.send({ ...photo, auto: true });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: photo.path });
  // Only the text editor is left to choose, so there is no question.
  h.send({ ...photo, pick: true });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: photo.path, text: true });
  h.send({ ...photo, viewType: 'default' });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: photo.path, text: true });

  const grid = file('sample.bytegrid');
  h.send({ ...grid, pick: true });
  const pick = await h.next('pick');
  const names = pick.items.map(item => item.label);
  assert.equal(names.at(-1), 'Text Editor');
  assert.ok(names.length > 1);
  h.result(pick, names.length - 1);
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: grid.path, text: true });
  await h.stop();
});

test('an editor that does not exist leaves the file to native code', async t => {
  const p = project(t);
  const h = await launch(t, p, extension);
  const path = join(p.root, 'photo.raw');
  writeFileSync(path, Buffer.from([0]));
  h.send({ type: 'openEditor', path, readError: 'Binary', viewType: 'gone.editor' });
  assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path });
  await h.stop(/Error: No custom editor registered for gone\.editor/);
});

test('extensions read the defaults of the settings for opening files', async t => {
  const p = project(t);
  const defaults = {
    'explorer.decorations.colors': true,
    'explorer.decorations.badges': true,
    'files.restoreUndoStack': true,
    'workbench.editorLargeFileConfirmation': 1024,
    'workbench.editor.defaultBinaryEditor': '',
  };
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'defaults', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { window, workspace } = require('vscode');
    exports.activate = () => {
      const settings = workspace.getConfiguration();
      const read = ${JSON.stringify(Object.keys(defaults))}.map(key => [key, settings.inspect(key)?.defaultValue]);
      window.showInformationMessage(JSON.stringify(Object.fromEntries(read)));
    };
  `);
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), defaults);
  await h.stop();
});
