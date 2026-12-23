import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/fixture');

test('Command activation, picker, input box, panel URLs, messaging and disposal', async t => {
  const h = await launch(t, project(t), fixture);
  assert.equal(h.ready.extensions[0].commands[0].id, 'test.document');
  h.command('test.ui');
  const pick = await h.next('pick');
  assert.equal(pick.title, 'Choose');
  assert.equal(pick.items[1].label, 'b');
  h.result(pick, pick.items[1].handle);
  const input = await h.next('pick');
  assert.equal(input.placeholder, 'Text');
  assert.equal(input.items, undefined);
  h.result(input, 'input');
  assert.deepEqual(await h.message(), ['b', 'input']);
  h.command('test.panel');
  const panel = await h.next('panel');
  assert.ok(panel.enableScripts && panel.roots.some(root => !relative(root, fixture)));
  const [csp, resource] = panel.html.split(' ');
  const windows = process.platform === 'win32';
  assert.equal(csp, windows ? 'https://vscode-resource.local' : 'vscode-resource:');
  const url = new URL(resource);
  assert.equal(url.protocol + '//' + url.host, windows ? 'https://vscode-resource.local' : 'vscode-resource://local');
  assert.match(url.pathname, /\/a%20b\.js$/);
  assert.equal(decodeURIComponent(url.pathname), decodeURIComponent(pathToFileURL(join(fixture, 'a b.js')).pathname));
  h.send({ type: 'webviewMessage', id: panel.id, message: { ok: true } });
  assert.deepEqual((await h.next('postMessage')).message, { echoed: { ok: true } });
  h.send({ type: 'panelFocus', id: null });
  assert.deepEqual(await h.message(), [false, false]);
  h.send({ type: 'panelFocus', id: panel.id });
  assert.deepEqual(await h.message(), [true, true]);
  h.send({ type: 'dispose', id: panel.id });
  assert.equal(await h.message(), 'disposed');
  assert.match(await h.stop(), /Fixture activated/);
});

test('Language activation, UTF-16, document edits, save, diagnostics, formatting and completion', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const path = p.path;
  const doc = { type: 'document', path, languageId: 'javascript', active: true, dirty: false,
    text: '🐈hi\nabc', version: 1, anchor: { line: 0, character: 2 }, activePosition: { line: 0, character: 4 } };
  h.send(doc);
  assert.equal((await h.next('status')).command, 'test.document');
  assert.equal((await h.next('diagnostics')).items[0].character, 2);
  assert.match((await h.next('channelAppend')).text, /output ready/);
  h.command('test.document');
  assert.deepEqual(await h.message(), [doc.text, 'javascript', 1, false, 4]);
  h.command('test.edit');
  for (const text of ['🐈ok\nabc', '🐈ok\nXabc']) {
    const edit = await h.next('edit');
    assert.equal(edit.version, doc.version);
    assert.equal(edit.text, text);
    h.send(Object.assign(doc, { text, version: doc.version + 1, dirty: true }));
    h.result(edit);
  }
  const selection = await h.next('selection');
  assert.deepEqual(selection.activePosition, { line: 1, character: 1 });
  h.send(selection);
  const save = await h.next('saveRequest');
  h.send({ type: 'save', path });
  h.result(save);
  assert.deepEqual(await h.message(), [doc.text, false]);
  assert.match((await h.next('channelAppend')).text, /saved 3/);
  h.send({ type: 'complete', session: 1, version: doc.version, path, position: selection.activePosition });
  const suggestions = await h.next('completions');
  assert.deepEqual(suggestions.items[0], {
    id: 1, label: 'example', detail: 'detail', kind: 9, insert: 'example(${1:arg})', snippet: true, start: 0, asked: 1, replace: 4,
  });
  h.send({ type: 'format', path });
  const formatted = await h.next('edit');
  assert.equal(formatted.text, '🐈ok\nformatted');
  h.result(formatted);
  h.send({ type: 'blur' });
  h.send({ type: 'close', path });
  await h.stop();
});

test('Configuration, workspace files and extension state across restarts', async t => {
  const p = project(t);
  for (const count of [1, 2]) {
    if (count === 2) {
      mkdirSync(join(p.root, '.vscode'));
      writeFileSync(join(p.root, '.vscode/settings.json'), '{ // test JSONC\n"test.setting": "custom", }');
    }
    const h = await launch(t, p, fixture);
    h.command('test.state');
    assert.deepEqual(await h.message(), [count, count === 1 ? 'default' : 'custom', 'source']);
    await h.stop();
  }
});

test('Contributed webview views support activation, reveal, visibility and disposal', async t => {
  const h = await launch(t, project(t), fixture);
  const id = 'test.view.focus';
  assert.ok(h.ready.extensions[0].commands.some(command => command.id === id));
  h.command(id);
  const panel = await h.next('panel');
  assert.equal(panel.title, 'Test view');
  assert.equal(panel.viewId, 'test.view');
  assert.deepEqual(panel.roots, []);
  assert.ok(panel.enableScripts);
  h.send({ type: 'panelFocus', id: null });
  assert.equal(await h.message(), false);
  h.command(id);
  assert.equal((await h.next('reveal')).id, panel.id);
  h.send({ type: 'panelFocus', id: panel.id });
  assert.equal(await h.message(), true);
  h.send({ type: 'dispose', id: panel.id });
  assert.equal(await h.message(), 'view disposed');
  await h.stop();
});

test('Open requests and rejected edits preserve the native document as source of truth', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.command('test.open');
  const open = await h.next('open');
  assert.equal(open.path, p.path);
  h.send({ type: 'document', path: p.path, version: 1, active: true, dirty: false,
    text: 'text', languageId: 'javascript' });
  h.result(open);
  assert.equal(await h.message(), 'text');
  h.command('test.edit');
  h.result(await h.next('edit'), null, false);
  assert.equal(await h.message(), 'failed');
  h.command('test.document');
  assert.deepEqual(await h.message(), ['text', 'javascript', 1, false, 0]);
  await h.stop();
});

test('ES module entry points load the upstream vscode module and deactivate on EOF', async t => {
  const p = project(t);
  const root = join(p.dir, 'module');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name: 'esm', version: '1.0.0', type: 'module', main: './main.js', engines: { vscode: '^1.110.0' },
    contributes: { commands: [{ command: 'test.esm', title: 'ESM' }] },
  }));
  writeFileSync(join(root, 'main.js'), `
    import { commands, window, version } from 'vscode';
    import { writeFileSync } from 'node:fs';
    export function activate(context) {
      context.subscriptions.push(commands.registerCommand('test.esm',
        () => window.showInformationMessage(version)));
    }
    export function deactivate() { writeFileSync(new URL('deactivated', import.meta.url), 'yes'); }
  `);
  const h = await launch(t, p, root);
  h.command('test.esm');
  assert.equal((await h.next('message')).text, '1.150.0');
  await h.stop();
  assert.equal(readFileSync(join(root, 'deactivated'), 'utf8'), 'yes');
});
