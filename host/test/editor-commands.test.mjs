import assert from 'node:assert/strict';
import test from 'node:test';
import { resolve } from 'node:path';
import { editorCommands } from '../src/editor-commands.mjs';
import { nativeCommands } from '../src/native-commands.mjs';
import { launch, project } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

async function setup(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/multi-cursor-fixture'));
  await h.next('menus');
  const doc = { type: 'document', path: p.path, tabId: 'text:1', text: 'one two', version: 3,
    anchor: pos(0, 0), activePosition: pos(0, 0), active: true, languageId: 'plaintext' };
  const run = (...args) => h.send({ type: 'command', id: 'test.cursorCommands', args });
  return { h, doc, run };
}

test('extensions discover and run every native editor command with its arguments', async t => {
  const { h, doc, run } = await setup(t);
  h.send({ type: 'command', id: 'test.allCommands', args: [] });
  const ids = new Set(await h.message());
  for (const id of [...editorCommands, ...nativeCommands, 'workbench.action.files.saveAll', 'editor.action.changeAll']) {
    assert.ok(ids.has(id), id);
  }
  h.send(doc);
  const args = { text: 'x', to: 'down', by: 'page', value: 2, lineNumber: 4 };
  for (const command of editorCommands) {
    run(command, args);
    const { requestId, ...event } = await h.next('editorCommand');
    assert.deepEqual(event, { type: 'editorCommand', path: doc.path, tabId: 'text:1', version: 3, command, args });
    h.result({ requestId });
    assert.deepEqual(await h.message(), { ok: true });
  }
  for (const [command, value, error] of [
    ['type', undefined, /needs a text/], ['default:type', { text: 4 }, /needs a text/],
    ['paste', {}, /needs a text/], ['editorScroll', undefined, /needs a direction/],
    ['revealLine', { lineNumber: null }, /needs a lineNumber/], ['scrollLineUp', 'fast', /Illegal argument/],
  ]) {
    run(command, value);
    assert.match((await h.message()).error, error);
  }
  await h.stop();
});

test('a native command gets one URI or a list of them with their file paths', async t => {
  const { h, run } = await setup(t);
  const command = 'workbench.extensions.command.installFromVSIX';
  const uri = name => ({ $mid: 1, scheme: 'file', path: '/packages/' + name });
  const plain = name => ({ scheme: 'file', path: '/packages/' + name, fsPath: resolve('/packages/' + name).replace(/^[A-Z]:/i, '') });
  run(command, [uri('one.vsix'), uri('two.vsix')]);
  const several = await h.next('nativeCommand');
  assert.deepEqual([several.id, several.arg], [command, [plain('one.vsix'), plain('two.vsix')]]);
  h.result(several);
  assert.deepEqual(await h.message(), { ok: true });
  run(command, uri('one.vsix'));
  const one = await h.next('nativeCommand');
  assert.deepEqual(one.arg, plain('one.vsix'));
  h.result(one);
  assert.deepEqual(await h.message(), { ok: true });
  run(command, [uri('one.vsix'), uri('two.vsix')]);
  h.result(await h.next('nativeCommand'), undefined, false);
  assert.match((await h.message()).error, /Cannot run .* for file:.*one\.vsix, file:.*two\.vsix/);
  await h.stop();
});

test('an editor command follows text typed while its request was on the way', async t => {
  const { h, doc, run } = await setup(t);
  h.send(doc);
  run('type', { text: 'a' });
  const first = await h.next('editorCommand');
  h.send({ ...doc, version: 4, text: 'zone two' });
  h.result(first, undefined, false);
  const second = await h.next('editorCommand');
  assert.equal(first.version, 3);
  assert.equal(second.version, 4);
  // A refusal for the current text, as in a read-only editor, is final.
  h.result(second, undefined, false);
  assert.deepEqual(await h.message(), { ok: true });
  await h.stop();
});

test('a burst of commands reaches the editor in order, each for the current text', async t => {
  const { h, doc, run } = await setup(t);
  h.send(doc);
  const list = [...'abcdef'].map(text => ['type', { text }]);
  list.splice(3, 0, ['cursorMove', { to: 'left' }], ['editor.action.selectToBracket', {}]);
  for (const args of list) run(...args);
  let version = doc.version;
  for (const [command] of list) {
    const event = await h.next('editorCommand');
    // Nothing else may be on its way while this one changes the text.
    assert.ok(!h.pendingTypes().includes('editorCommand'));
    assert.deepEqual([event.command, event.version], [command, version]);
    h.send({ ...doc, version: ++version, text: doc.text + version });
    h.result(event);
  }
  await h.stop();
});

test('workbench commands and editors without a document take the native route', async t => {
  const { h, run } = await setup(t);
  const filter = { query: 'needle', isRegex: true, filesToInclude: 'src/**' };
  const views = { viewIds: ['outline', 'timeline'], destinationId: 'workbench.view.scm' };
  for (const [command, arg] of [
    ...[...nativeCommands].filter(id => id !== 'vscode.moveViews').map(id => [id]),
    ['vscode.moveViews', views],
    ['workbench.action.findInFiles', filter], ['workbench.action.openSettings', 'editor.tabSize'],
  ]) {
    run(command, ...(arg === undefined ? [] : [arg]));
    const { requestId, ...event } = await h.next('nativeCommand');
    assert.deepEqual(event, arg === undefined ? { type: 'nativeCommand', id: command } : { type: 'nativeCommand', id: command, arg });
    h.result({ requestId });
    assert.deepEqual(await h.message(), { ok: true });
  }
  run('undo');
  const undo = await h.next('nativeCommand');
  assert.deepEqual([undo.id, undo.arg], ['undo', {}]);
  h.result(undo, undefined, false);
  assert.deepEqual(await h.message(), { ok: true });
  run('vscode.moveViews', { ...views, viewIds: 'outline' });
  assert.match((await h.message()).error, /Invalid arguments/);
  // Approvals and unknown commands are not reachable this way.
  for (const command of ['workbench.trust.manage', 'workbench.action.quit', 'workbench.action.nope']) {
    run(command);
    assert.match((await h.message()).error, /not found|does not exist/);
  }
  await h.stop();
});
