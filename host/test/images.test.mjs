import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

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

  // The same for sound and videos.
  for (const [name, title, id] of [
    ['clip.WebM', 'Video Preview', 'vscode.videoPreview'], ['song.oga', 'Audio Preview', 'vscode.audioPreview'],
    ['book.PDF', 'PDF Preview', 'vscode.pdfPreview'],
  ]) {
    const media = file(name);
    h.send({ ...media, auto: true, wanted: id });
    assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: media.path });
    h.send({ ...media, pick: true });
    const choice = await h.next('pick');
    assert.deepEqual(choice.items.map(item => item.label), [title, 'Text Editor']);
    h.result(choice, 0);
    assert.deepEqual(await h.next('noEditor'), { type: 'noEditor', path: media.path, view: id });
  }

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

test('comparisons of pictures bring the contents that only a provider has', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'versions', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { commands, EventEmitter, FileType, Uri, window, workspace } = require('vscode');
    exports.activate = context => {
      context.subscriptions.push(workspace.registerFileSystemProvider('old', {
        onDidChangeFile: new EventEmitter().event, watch() {}, readDirectory: () => [],
        stat: () => ({ type: FileType.File, ctime: 0, mtime: 0, size: 3 }),
        readFile: uri => uri.path.endsWith('svg') ? Buffer.from('<svg/>') : Buffer.from([255, 0, 1]),
        writeFile() {}, createDirectory() {}, delete() {}, rename() {},
      }, { isReadonly: true }), commands.registerCommand('test.compare', (left, right) =>
        commands.executeCommand('vscode.diff', Uri.parse(left), Uri.parse(right), 'Versions', { viewColumn: 2, preserveFocus: true })
          .then(() => 'shown', error => error.message).then(window.showInformationMessage)));
      const keys = ['workbench.diffEditorAssociations', 'imageCarousel.explorerContextMenu.enabled',
        'mediaPreview.video.autoPlay', 'mediaPreview.video.loop'];
      window.showInformationMessage(JSON.stringify(keys.map(key => workspace.getConfiguration().inspect(key).defaultValue)));
    };
  `);
  mkdirSync(join(p.root, '.vscode'), { recursive: true });
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({
    'workbench.diffEditorAssociations': { '*.text.svg': 'default' }, 'workbench.editorAssociations': { '*.svg': 'default', '*.own.svg': 'imagePreview.previewEditor' },
  }));
  const h = await launch(t, p, p.dir);
  assert.deepEqual(await h.message(), [{}, true, false, false]);
  const compare = (...args) => h.send({ type: 'command', id: 'test.compare', args });
  const file = fileUri(join(p.root, 'photo.png'));
  compare('old:/photo.png', file);
  const { requestId, ...request } = await h.next('imageDiff');
  assert.deepEqual(request, {
    type: 'imageDiff', title: 'Versions', original: 'old:/photo.png', modified: file, before: '/wAB', column: 1, preserveFocus: true,
  });
  h.result({ requestId });
  assert.equal((await h.next('message')).text, 'shown');

  // The right side decides. A picture beside a text is no text.
  compare('old:/photo.png', 'old:/notes.txt');
  assert.match((await h.next('message')).text, /^Diff requires/);

  // Drawings are pictures, unless the settings name the text editor.
  for (const name of ['a.svg', 'own.text.svg']) {
    compare('old:/a.svg', 'old:/' + name);
    const text = await h.next('diff');
    assert.equal(text.after, '<svg/>');
    h.result(text);
    assert.equal((await h.next('message')).text, 'shown');
  }
  compare('old:/a.svg', 'old:/b.own.svg');
  const drawing = await h.next('imageDiff');
  assert.equal(drawing.after, Buffer.from('<svg/>').toString('base64'));
  h.result(drawing, undefined, false);
  assert.equal((await h.next('message')).text, 'Could not open the diff editor');

  // The user can choose another editor for a comparison that is open.
  const [original, modified] = ['old:/a.svg', 'old:/b.own.svg'];
  const again = { type: 'compareAs', original, modified, title: 'Versions', insteadOf: 'tab-1' };
  h.send({ ...again, viewType: 'default' });
  const text = await h.next('diff');
  assert.deepEqual([text.before, text.after, text.title, text.insteadOf], ['<svg/>', '<svg/>', 'Versions', 'tab-1']);
  h.result(text);
  h.send({ ...again, viewType: view });
  const picture = await h.next('imageDiff');
  assert.deepEqual([picture.original, picture.modified, picture.after, picture.insteadOf], [original, modified, drawing.after, 'tab-1']);
  h.result(picture);

  // Sounds and videos have their players, and PDF files have none for this.
  for (const name of ['a.mp3', 'a.webm']) {
    compare('old:/' + name, file.replace('photo.png', name));
    const played = await h.next('imageDiff');
    assert.deepEqual([played.before, played.after], ['/wAB', undefined]);
    h.result(played);
    assert.equal((await h.next('message')).text, 'shown');
  }
  compare('old:/a.pdf', 'old:/b.pdf');
  assert.match((await h.next('message')).text, /^Diff requires/);
  await h.stop(/Error: (Diff requires UTF-8|Could not open the diff editor)/g);
});
