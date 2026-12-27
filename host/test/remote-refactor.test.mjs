// The preview of a refactoring that changes files of another computer, with the
// real client and a server of its own.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test, { before } from 'node:test';
import { buildServer } from '../build-server.mjs';
import { displayPath, launch, project } from './helpers.mjs';

let server;
before(async () => { server = await buildServer(); });

const address = path => 'vscode-remote://test%2Bbox' + encodeURI(displayPath(path).replaceAll('\\', '/').replace(/^(?!\/)/, '/'))
  .replace(/^\/[A-Za-z]:/, drive => drive.toLowerCase().replace(':', '%3A'));

// Renames a word in two files. It runs here, and the files are there.
const manifest = { name: 'words', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' }, main: 'main.cjs',
  extensionKind: ['ui'], activationEvents: ['*'] };
function activate() {
  const at = name => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name);
  v.languages.registerRenameProvider('*', {
    provideRenameEdits(document, position, name) {
      const edit = new v.WorkspaceEdit();
      edit.replace(at('main.txt'), new v.Range(0, 0, 0, 4), name);
      edit.replace(at('deep/other.txt'), new v.Range(1, 4, 1, 8), name);
      edit.createFile(at('main.txt'), { ignoreIfExists: true });
      edit.deleteFile(at('gone.txt'), { ignoreIfNotExists: true });
      edit.renameFile(at('old.txt'), at('new.txt'));
      return edit;
    },
  });
  v.window.showInformationMessage('"ready"');
}

test('closed files of the other computer are in the preview with their text', async t => {
  const p = project(t), there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  for (const folder of ['files/deep', 'home', 'server']) mkdirSync(join(there, folder), { recursive: true });
  const main = join(files, 'main.txt'), other = join(files, 'deep', 'other.txt');
  writeFileSync(main, 'word one');
  writeFileSync(other, 'first\r\nuse word\r\n');
  writeFileSync(join(files, 'old.txt'), 'old');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify(manifest));
  writeFileSync(join(p.dir, 'main.cjs'), "const v = require('vscode'); exports.activate = " + activate);
  p.env = {
    CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted: true,
      folder: { uri: address(files), name: 'files' }, far: { first: 2, extensions: [] } }),
  };
  const h = await launch(t, p, join(import.meta.dirname, 'remote-fixture'), p.dir);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  assert.equal(await h.message(), 'ready');
  const path = address(main), position = { line: 0, character: 1 };
  h.send({ type: 'document', path, version: 1, languageId: 'plaintext', text: 'word two', dirty: true, active: true, activePosition: position });
  h.send({ type: 'language', feature: 'renameSymbol', path, version: 1, position });
  h.result(await h.next('pick'), { preview: 'text' });
  const seen = await h.next('refactorPreview');
  // What an editor shows counts, and a closed file is read over there.
  assert.deepEqual(seen.files, [
    { uri: path, text: 'word two' }, { uri: address(other), text: 'first\nuse word\n' }, { uri: address(join(files, 'old.txt')), text: 'old' },
  ]);
  assert.deepEqual(seen.edits.map(({ kind, path, target }) => [kind, path, target?.path]), [
    ['text', path, undefined], ['text', address(other), undefined], ['rename', address(join(files, 'old.txt')), address(join(files, 'new.txt'))],
  ]);
  // Somebody changes it while the user looks.
  writeFileSync(other, 'first\nuse words\n');
  h.result(seen, [0, 1]);
  const { text } = await h.next('message');
  assert.match(text, /Cannot apply refactoring because 'deep\/other\.txt' has changed in the meantime/);
  await h.stop(/.*/g);
});
