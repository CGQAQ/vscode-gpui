import assert from 'node:assert/strict';
import { mkdirSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';
import { createSnippetFiles } from '../dist/snippet-files.mjs';

const pos = (line, character) => ({ line, character });

function places(t) {
  const p = project(t);
  const home = join(p.dir, 'state', 'snippets'), folder = join(p.root, '.vscode');
  mkdirSync(home, { recursive: true });
  mkdirSync(folder);
  const save = (dir, name, value) =>
    writeFileSync(join(dir, name), typeof value === 'string' ? value : JSON.stringify(value));
  return { ...p, home, folder, save };
}

test('own snippets belong to a language or name their scopes, and come before those of extensions', async t => {
  const { dir, root, home, folder, save } = places(t);
  save(home, 'javascript.json', { Mine: { prefix: 'mine', body: 'mine', scope: 'python' } });
  save(home, 'all.code-snippets', { Any: { body: 'any' }, Py: { scope: 'python, rust', body: 'py' } });
  save(home, 'notes.txt', '{"Text":{"body":"no"}}');
  save(folder, 'team.code-snippets', { Team: { body: 'team', include: '*.test.js' } });
  save(folder, 'settings.json', { Setting: { body: 'no' } });
  const extension = join(dir, 'extension');
  mkdirSync(extension);
  save(extension, 'a.json', { Added: { body: 'added' } });
  const get = createSnippetFiles([{
    name: 'A', extensionLocation: { fsPath: extension }, contributes: { snippets: [{ language: 'javascript', path: 'a.json' }] },
  }], { home, folders: () => [root, join(dir, 'missing')] });
  const list = async (...args) => (await get(...args)).map(({ name, source }) => [name, source]);
  assert.deepEqual(await list('javascript', join(root, 'a.test.js')), [
    ['Any', 'Global User Snippet'], ['Mine', 'User Snippet'], ['Team', 'Workspace Snippet'], ['Added', 'A'],
  ]);
  assert.deepEqual(await list('python', join(root, 'a.py')), [['Any', 'Global User Snippet'], ['Py', 'Global User Snippet']]);
});

test('a changed, new or removed file counts right away, and an unfinished one still works', async t => {
  const { root, home, save } = places(t);
  const get = createSnippetFiles([], { home, folders: () => [root] });
  const names = async () => (await get('rust')).map(snippet => snippet.name);
  assert.deepEqual(await names(), []);
  save(home, 'rust.json', { One: { body: '1' } });
  assert.deepEqual(await names(), ['One']);
  save(home, 'rust.json', '{ // mine\n "One": { "body": "1" }, "Two": { "body": "2" }, "Three": ');
  utimesSync(join(home, 'rust.json'), 1, 1);
  assert.deepEqual(await names(), ['One', 'Two']);
  save(home, 'rust.json', '{}');
  assert.deepEqual(await names(), []);
});

test('a link in a folder of the workspace does not lead to other files', { skip: process.platform === 'win32' }, async t => {
  const { dir, root, home, folder, save } = places(t);
  save(dir, 'far.json', { Far: { body: 'far' } });
  symlinkSync(join(dir, 'far.json'), join(folder, 'far.code-snippets'));
  const get = createSnippetFiles([], { home, folders: () => [root] });
  assert.deepEqual(await get('rust'), []);
  symlinkSync(join(dir, 'far.json'), join(home, 'far.code-snippets'));
  assert.deepEqual((await get('rust')).map(snippet => snippet.name), ['Far']);
});

test('templates are listed once for each of their languages', async t => {
  const { root, home, save } = places(t);
  save(home, 'start.code-snippets', {
    Both: { scope: 'typescript,javascript', isFileTemplate: true, body: 'x' }, Any: { isFileTemplate: true, body: 'y' },
    Other: { scope: 'javascript', body: 'z' }, Hidden: { isFileTemplate: true, body: 'y', exclude: '*.js' },
  });
  const get = createSnippetFiles([], { home, folders: () => [root] });
  assert.deepEqual((await get.templates(join(root, 'test.js'))).map(({ name, language }) => [name, language]),
    [['Any', ''], ['Both', 'javascript'], ['Both', 'typescript']]);
});

const wrap = name => ({ prefix: name.toLowerCase(), body: ['if (${1:' + name + '}) {', '\t$TM_SELECTED_TEXT', '}$0'] });

// Rust, because VS Code has no snippets of its own for it.
async function start(t, snippets, { text = 'run();', settings } = {}) {
  const p = places(t);
  p.save(p.home, 'rust.json', snippets);
  if (settings) p.save(p.folder, 'settings.json', settings);
  const h = await launch(t, p);
  const doc = {
    type: 'document', path: p.path, version: 1, languageId: 'rust', explicitLanguage: true, text,
    anchor: pos(0, 0), activePosition: pos(0, text.length), dirty: false, active: true,
  };
  h.send(doc);
  const actions = () => h.send({
    type: 'language', feature: 'codeAction', path: p.path, version: 1, position: pos(0, text.length), anchor: pos(0, 0),
  });
  return { ...p, h, doc, actions };
}

test('Surround with Snippet offers only snippets that keep the selection', async t => {
  const { h, folder, save, doc } = await start(t, {
    Check: { ...wrap('Check'), description: 'Only if' }, Plain: { prefix: 'plain', body: '\\$TM_SELECTED_TEXT' },
    Upper: { body: '${SELECTION/(.*)/${1:/upcase}/}' },
  });
  save(folder, 'team.code-snippets', { Team: wrap('Team') });
  h.command('editor.action.surroundWithSnippet');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(({ label, description, detail, group }) => [label, description, detail, group]), [
    ['check', 'Check', 'Only if', 'User Snippets'], ['Upper', undefined, '${SELECTION/(.*)/${1:/upcase}/}', 'User Snippets'],
    ['team', 'Team', 'if (${1:Team}) { $TM_SELECTED_TEXT }$0', 'Workspace Snippets'],
  ]);
  h.result(pick, 0);
  const edit = await h.next('edit');
  assert.equal(edit.text, 'if (Check) {\n\trun();\n}');
  assert.deepEqual(edit.tabstops[0], { index: 1, start: 4, end: 9 });
  h.result(edit);
  // Without a selection there is nothing to surround.
  h.send({ type: 'selection', path: doc.path, anchor: pos(0, 0), activePosition: pos(0, 0) });
  h.command('editor.action.surroundWithSnippet');
  h.command('editor.action.showSnippets');
  assert.equal((await h.next('pick')).title, 'Insert Snippet');
  await h.stop();
});

test('Fill File with Snippet replaces the text and changes the language first', async t => {
  const { h, home, save, path } = await start(t, { Other: wrap('Other') }, { text: 'old\ntext' });
  // Languages of VS Code have a few templates, also without own snippets.
  h.command('workbench.action.populateFileFromSnippet');
  const other = await h.next('pick');
  assert.deepEqual(other.items.map(({ label, group }) => [label, group]).slice(0, 2),
    [['html doc', 'HTML'], ['class', 'JavaScript']]);
  h.result(other, 0, false);
  save(home, 'start.code-snippets', {
    Page: { scope: 'html', isFileTemplate: true, prefix: 'page', body: '$BLOCK_COMMENT_START ${1:Title} $BLOCK_COMMENT_END' },
    Any: { isFileTemplate: true, body: 'any' },
  });
  h.command('workbench.action.populateFileFromSnippet');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(({ label, group }) => [label, group]).slice(0, 3),
    [['Any', undefined], ['page', 'HTML'], ['html doc', 'HTML']]);
  h.result(pick, 1);
  assert.deepEqual({ ...await h.next('mode') }, { type: 'mode', path, languageId: 'html', version: 1 });
  const edit = await h.next('edit');
  assert.match(edit.text, /Title/);
  assert.doesNotMatch(edit.text, /old|text/);
  h.result(edit);
  await h.stop();
});

test('code actions surround a selection and lead to the list if there are more than four', async t => {
  const names = ['A', 'B', 'C', 'D', 'E'];
  const { h, actions } = await start(t, Object.fromEntries(names.map(name => [name, wrap(name)])));
  actions();
  const pick = await h.next('codeActionList');
  assert.deepEqual(pick.items.map(item => item.label), ['A', 'B', 'C', 'D', 'More...']);
  h.result(pick, { index: 1 });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'if (B) {\n\trun();\n}');
  assert.equal(edit.tabstops.length, 2);
  h.result(edit);
  actions();
  h.result(await h.next('codeActionList'), { index: 4 });
  const more = await h.next('pick');
  assert.deepEqual([more.title, more.items.length], ['Surround with Snippet', 5]);
  await h.stop();
});

test('an empty file offers its templates, and a setting turns all of these actions off', async t => {
  const snippets = { Start: { isFileTemplate: true, body: 'start(${1:here});' }, Wrap: wrap('Wrap') };
  const { h, actions } = await start(t, snippets, { text: '' });
  actions();
  const pick = await h.next('codeActionList');
  assert.deepEqual(pick.items.map(item => item.label), ['Start with: Start']);
  h.result(pick, { index: 0 });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'start(here);');
  h.result(edit);
  await h.stop();
  const off = await start(t, snippets, { settings: { 'editor.snippets.codeActions.enabled': false } });
  off.actions();
  assert.match((await off.h.next('message')).text, /No code actions available/);
  await off.h.stop();
});
