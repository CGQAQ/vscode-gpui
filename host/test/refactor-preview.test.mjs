import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

function run(t, p, activate) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'refactoring', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return launch(t, p, p.dir);
}

// Renames a word in every file of the project and moves the open file.
function renames() {
  const files = ['test.js', 'other.js'];
  const at = name => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name);
  v.languages.registerRenameProvider('*', {
    async provideRenameEdits(document, position, name) {
      const edit = new v.WorkspaceEdit();
      for (const file of files) {
        const text = Buffer.from(await v.workspace.fs.readFile(at(file))).toString();
        for (const { index } of text.matchAll(/word/g)) {
          const start = new v.Position(0, index);
          edit.replace(at(file), new v.Range(start, start.translate(0, 4)), name);
        }
      }
      return edit;
    },
  });
  v.languages.registerCodeActionsProvider('*', {
    provideCodeActions(document) {
      const action = new v.CodeAction('Use text', v.CodeActionKind.RefactorRewrite);
      action.edit = new v.WorkspaceEdit();
      action.edit.replace(document.uri, new v.Range(0, 0, 0, 4), 'text');
      action.command = { title: 'Done', command: 'test.done' };
      return [action];
    },
  });
  v.commands.registerCommand('test.done', () => v.window.showInformationMessage('"done"'));
  v.window.showInformationMessage('"ready"');
}

async function fixture(t, settings = {}) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify(settings));
  const other = join(p.root, 'other.js');
  writeFileSync(p.path, 'word = word');
  writeFileSync(other, 'use(word)');
  const h = await run(t, p, renames);
  assert.equal(await h.message(), 'ready');
  const position = { line: 0, character: 1 };
  const document = { type: 'document', path: p.path, version: 4, languageId: 'javascript', text: 'word = word',
    dirty: false, active: true, activePosition: position };
  h.send(document);
  const ask = (feature, more) => h.send({ type: 'language', feature, path: p.path, version: 4, position, ...more });
  return { h, p, other, document, ask };
}

test('Shift+Enter shows the changes of a rename, and only the accepted ones are made', async t => {
  const { h, p, other, document, ask } = await fixture(t);
  ask('renameSymbol');
  const prompt = await h.next('pick');
  assert.equal(prompt.options.preview, true);
  assert.match(prompt.options.prompt, /^Enter to Rename, .*Enter to Preview$/);
  h.result(prompt, { preview: 'term' });
  const preview = await h.next('refactorPreview');
  assert.deepEqual(preview.files, [
    { uri: fileUri(p.path), text: 'word = word' }, { uri: fileUri(other), text: 'use(word)' },
  ]);
  assert.deepEqual(preview.edits.map(({ index, kind, path, start, end, text, confirm }) =>
    [index, kind, path, start.character, end.character, text, confirm]), [
    [0, 'text', p.path, 0, 4, 'term', false], [1, 'text', p.path, 7, 11, 'term', false],
    [2, 'text', other, 4, 8, 'term', false],
  ]);
  // The comparison takes the place of the editor.
  h.send({ ...document, active: false });
  h.result(preview, [1, 2]);
  const edit = await h.next('workspaceEdit');
  h.result(edit, null);
  assert.deepEqual(edit.changes.map(({ path, text }) => [path, text]), [[p.path, 'word = term'], [other, 'use(term)']]);
  assert.equal(edit.title, 'Renaming word to term');
  await h.stop();
});

test('discarded changes leave everything as it was and run no command', async t => {
  const { h, p, ask } = await fixture(t);
  ask('renameSymbol');
  h.result(await h.next('pick'), { preview: 'term' });
  h.result(await h.next('refactorPreview'), null, false);
  ask('codeAction', { command: 'editor.action.refactor' });
  const list = await h.next('codeActionList');
  assert.deepEqual([list.items[0].label, list.items[0].preview], ['Use text', true]);
  h.result(list, { index: 0, preview: true });
  const preview = await h.next('refactorPreview');
  assert.deepEqual(preview.edits.map(edit => edit.text), ['text']);
  h.result(preview, null, false);
  ask('codeAction', { command: 'editor.action.refactor' });
  h.result(await h.next('codeActionList'), { index: 0, preview: true });
  h.result(await h.next('refactorPreview'), [0]);
  const edit = await h.next('edit');
  assert.equal(edit.text, 'text = word');
  h.result(edit, null);
  assert.equal(await h.message(), 'done');
  assert.ok(!['edit', 'workspaceEdit', 'refactorPreview'].some(type => h.pendingTypes().includes(type)));
  assert.equal(readFileSync(p.path, 'utf8'), 'word = word');
  await h.stop();
});

test('a preview refuses to change a file that is different by then', async t => {
  const { h, p, other, document, ask } = await fixture(t);
  ask('renameSymbol');
  h.result(await h.next('pick'), { preview: 'term' });
  let preview = await h.next('refactorPreview');
  writeFileSync(other, 'use(it)');
  h.result(preview, [0, 1, 2]);
  assert.equal((await h.next('message')).text,
    "Cannot apply refactoring because 'other.js' has changed in the meantime.");
  writeFileSync(other, 'use(word)');
  ask('renameSymbol');
  h.result(await h.next('pick'), { preview: 'term' });
  preview = await h.next('refactorPreview');
  writeFileSync(other, 'use(it)');
  h.send({ ...document, version: 5, text: 'word' });
  h.result(preview, [0, 1, 2]);
  assert.equal((await h.next('message')).text,
    'Cannot apply refactoring because 2 other files have changed in the meantime.');
  assert.equal(readFileSync(p.path, 'utf8'), 'word = word');
  await h.stop();
});

test('without the setting a rename has no preview, and Enter changes the files at once', async t => {
  const { h, p, ask } = await fixture(t, { 'editor.rename.enablePreview': false });
  ask('renameSymbol');
  const prompt = await h.next('pick');
  assert.equal(prompt.options.preview, undefined);
  h.result(prompt, 'term');
  const edit = await h.next('workspaceEdit');
  assert.equal(edit.changes[0].path, p.path);
  h.result(edit, null);
  await h.stop();
});

test('a refactoring of more files saves them and names those that were closed', async t => {
  const { h, p, other, document, ask } = await fixture(t);
  ask('renameSymbol');
  h.result(await h.next('pick'), 'term');
  const edit = await h.next('workspaceEdit');
  h.send({ ...document, version: 5, text: 'term = term', dirty: true });
  h.send({ type: 'document', path: other, version: 1, languageId: 'javascript', text: 'use(term)', dirty: true });
  h.result(edit, null);
  const saves = [await h.next('saveRequest'), await h.next('saveRequest')];
  assert.deepEqual(saves.map(save => save.path), [p.path, other]);
  for (const save of saves) h.result(save, null);
  assert.deepEqual((await h.next('refactored')).paths, [other]);
  await h.stop();
});

test('edits that need an answer are listed with their type, and keep what does nothing', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/resource-fixture'));
  h.send({ type: 'document', path: p.path, text: 'source', languageId: 'javascript', version: 7, dirty: false, active: true });
  const ask = mode => h.send({ type: 'command', id: 'test.resources', args: [mode] });
  ask('confirm');
  const preview = await h.next('refactorPreview');
  assert.deepEqual(preview.edits.map(({ kind, label, confirm }) => [kind, label, confirm]), [['text', 'Fix', true]]);
  h.result(preview, [0]);
  const edit = await h.next('edit');
  assert.equal(edit.text, 'changedsource');
  h.result(edit, null);
  assert.equal((await h.message()).resourceEdit, true);
  await h.stop();
});
