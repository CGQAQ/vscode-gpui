// Snippets in folders of another computer, with the real client and a server
// of its own.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test, { before } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { buildServer } from '../build-server.mjs';
import { displayPath, launch, project } from './helpers.mjs';

let server;
before(async () => { server = await buildServer(); });

const address = path => 'vscode-remote://test%2Bbox' + encodeURI(displayPath(path).replaceAll('\\', '/').replace(/^(?!\/)/, '/'))
  .replace(/^\/[A-Za-z]:/, drive => drive.toLowerCase().replace(':', '%3A'));
const pos = (line, character) => ({ line, character });
const names = ['TM_FILENAME', 'TM_FILENAME_BASE', 'TM_FILEPATH', 'TM_DIRECTORY', 'TM_DIRECTORY_BASE', 'RELATIVE_FILEPATH', 'WORKSPACE_NAME', 'WORKSPACE_FOLDER'];
const where = { body: names.map(name => '$' + name) };
const wrap = { prefix: 'wrap', body: 'if ($TM_SELECTED_TEXT)$0', include: '**/deep/*.rs' };

/** Asks for the snippets of a file until they are these. Somebody can write them at any time. */
async function until(h, wanted) {
  for (let left = 60; ; left--) {
    h.command('editor.action.showSnippets');
    const pick = await h.next('pick');
    const own = pick.items.filter(({ group }) => group === 'Workspace Snippets').map(({ label }) => label);
    if (own.join() === wanted.join()) return pick;
    h.result(pick, null, false);
    assert.ok(left, own.join());
    await delay(50);
  }
}

function show(h, path, text) {
  h.send({ type: 'document', path, version: 1, languageId: 'rust', explicitLanguage: true, text,
    anchor: pos(0, 0), activePosition: pos(0, text.length), dirty: false, active: true });
}

async function start(t, { granted = true } = {}) {
  const p = project(t);
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  for (const folder of ['files/deep', 'home', 'server']) mkdirSync(join(there, folder), { recursive: true });
  p.env = {
    CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted,
      folder: { uri: address(files), name: 'files' }, far: { first: 1, extensions: [] } }),
  };
  const h = await launch(t, p, join(import.meta.dirname, 'remote-fixture'));
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const save = (name, value) => {
    mkdirSync(join(files, '.vscode'), { recursive: true });
    writeFileSync(join(files, '.vscode', name), JSON.stringify(value));
  };
  return { h, files, save };
}

test('snippets in a folder of another computer count, and those that come later too', async t => {
  const { h, files, save } = await start(t);
  const path = address(join(files, 'deep', 'one two.rs'));
  save('team.code-snippets', { Where: where, Wrap: wrap });
  save('other.json', { Other: { body: 'other' } });
  show(h, path, 'run();');
  const pick = await until(h, ['Where', 'wrap']);
  h.result(pick, pick.items.findIndex(({ label }) => label === 'Where'));
  const written = await h.next('edit');
  h.result(written, null, false);
  const base = displayPath(files).replace(/^[A-Z]:/, drive => drive.toLowerCase());
  const at = (...parts) => parts.join(process.platform === 'win32' ? '\\' : '/');
  assert.deepEqual(written.text.split('\n'), ['one two.rs', 'one two', at(base, 'deep', 'one two.rs'), at(base, 'deep'), 'deep',
    at('deep', 'one two.rs'), 'files', base]);
  // Quick Fix offers them, too.
  h.send({ type: 'language', feature: 'codeAction', path, version: 1, position: pos(0, 6), anchor: pos(0, 0) });
  const fixes = await h.next('codeActionList');
  assert.deepEqual(fixes.items.map(({ label }) => label), ['Wrap']);
  h.result(fixes, { index: 0 });
  const edit = await h.next('edit');
  assert.equal(edit.text, 'if (run();)');
  h.result(edit);
  // The files are read again after they have changed.
  save('more.code-snippets', { More: { body: 'more' } });
  save('team.code-snippets', { Team: { body: 'team' } });
  h.result(await until(h, ['More', 'Team']), null, false);
  save('team.code-snippets', {});
  h.result(await until(h, ['More']), null, false);
  await h.stop();
});

test('in Restricted Mode the snippets of the folder do not count', async t => {
  const { h, files, save } = await start(t, { granted: false });
  save('team.code-snippets', { Team: { body: 'team' } });
  show(h, address(join(files, 'a.rs')), 'run();');
  h.command('editor.action.showSnippets');
  assert.equal((await h.next('message')).text, 'No snippets available for rust.');
  await h.stop();
});
