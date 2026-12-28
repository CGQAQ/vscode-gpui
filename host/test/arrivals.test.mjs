// An extension that comes while the others run starts at once.
import assert from 'node:assert/strict';
import { cpSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

const guest = resolve('test/late-fixture'), watcher = resolve('test/late-watcher');

async function start(t, options, ...more) {
  const p = project(t), h = await launch(t, { ...p, ...options }, watcher, ...more);
  const report = async () => {
    h.send({ type: 'command', id: 'watcher.report', args: [] });
    for (;;) {
      const text = await h.message();
      if (text.started) return text;
    }
  };
  const document = (name, languageId, text) => ({ type: 'document', path: join(p.root, name), text, version: 1, languageId, active: true });
  return { p, h, report, document };
}

/** A copy of the guest with other parts in its manifest. */
function variant(p, change) {
  const root = join(p.root, 'variant');
  cpSync(guest, root, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
  change(manifest);
  writeFileSync(join(root, 'package.json'), JSON.stringify(manifest));
  return root;
}

test('a new extension joins the others, with all that its manifest has', async t => {
  const { p, h, report, document } = await start(t);
  mkdirSync(join(p.root, '.vscode'), { recursive: true });
  const before = await report();
  assert.deepEqual([before.size, before.tabs, before.languages, before.commands], [null, 4, false, []]);
  h.send({ type: 'addExtensions', roots: [guest] });
  const { extensions, late, modes, comments, icons, preferences, settingDefaults } = await h.next('ready');
  assert.equal(late, true);
  assert.deepEqual(extensions.map(({ id, root }) => [id, root]), [['late.watcher', 0], ['late.guest', 1]]);
  assert.ok(extensions[1].commands.some(({ id, title }) => id === 'guest.hello' && title === 'Guest: Hello'));
  assert.deepEqual(modes.map(({ id, extensions }) => [id, extensions]), [['late', ['.late']]]);
  assert.deepEqual(comments.late, { line: ';;' });
  assert.ok(icons.some(({ id }) => id === 'guest-face'));
  assert.ok(JSON.stringify(preferences).includes('late.size'));
  assert.deepEqual(settingDefaults['[late]'], { 'editor.tabSize': 3 });
  let themes;
  do themes = await h.next('themes'); while (!themes.items.length);
  assert.deepEqual(themes.items.map(({ id }) => id), ['Guest Dark']);
  let types;
  do ({ types } = await h.next('editorTypes')); while (!types.some(({ id }) => id === 'guest.picture'));

  // The first one still runs, and has heard of it.
  const after = await report();
  assert.equal(after.started, before.started);
  assert.deepEqual(after.seen, ['setting 7', 'extensions 1']);
  assert.deepEqual([after.size, after.tabs, after.languages, after.active], [7, 3, true, false]);

  // Nothing of it has run yet. A file of its language starts it.
  const doc = document('a.late', 'late', 'room one');
  h.send({ ...doc, explicitLanguage: true });
  let menus;
  do menus = await h.next('menus'); while (!menus.title?.length);
  assert.deepEqual(menus.title.map(({ id, icon }) => [id, icon !== undefined]), [['guest.hello', true]]);
  assert.ok(menus.bindings.some(({ id, key }) => id === 'guest.hello' && key.includes('h')));
  h.send({ type: 'semanticTokens', path: doc.path, version: 1, session: 1, start: { line: 0, character: 0 }, end: { line: 0, character: 8 } });
  const { data, legend } = await h.next('semanticTokens');
  assert.deepEqual(legend, ['@tm/0/#C586C0']);
  assert.deepEqual(data.slice(0, 3), [0, 0, 4]);
  h.send({ type: 'complete', path: doc.path, session: 1, version: 1, position: { line: 0, character: 4 }, anchor: { line: 0, character: 4 } });
  assert.ok((await h.next('completions')).items.some(({ label }) => label === 'room'));
  h.send({ type: 'command', id: 'guest.hello', args: [] });
  assert.equal((await h.next('message')).text, 'Hello from the guest with 7, stored 1');
  assert.equal((await report()).active, true);
  h.send({ type: 'treeAction', op: 'show', id: 'guest.tree' });

  // A task with its own matcher.
  h.send({ type: 'task', op: 'detect', token: 7, folder: 0 });
  assert.ok(JSON.stringify(await h.next('task')).includes('clean'));
  await h.stop();
});

test('what has happened before starts a new extension', async t => {
  const { p, h, document } = await start(t);
  h.send(document('b.js', 'javascript', '1'));
  await h.next('menus');
  const root = variant(p, manifest => { manifest.activationEvents = ['onLanguage:javascript']; });
  h.send({ type: 'addExtensions', roots: [root] });
  await h.next('ready');
  for (;;) {
    const { id, status } = await h.next('extensionRuntime');
    if (id === 'late.guest' && status === 'Active') break;
  }
  await h.stop();
});

test('a file in the folder starts a new extension', async t => {
  const { p, h } = await start(t);
  writeFileSync(join(p.root, 'guests.txt'), '');
  const root = variant(p, manifest => { manifest.activationEvents = ['workspaceContains:guests.txt']; });
  h.send({ type: 'addExtensions', roots: [root] });
  await h.next('ready');
  for (;;) {
    const { id, status } = await h.next('extensionRuntime');
    if (id === 'late.guest' && status === 'Active') break;
  }
  await h.stop();
});

test('an extension that was off joins the others, and so does what needs it', async t => {
  const p = project(t);
  // Needs the guest.
  const root = join(p.root, 'friend');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({ name: 'friend', publisher: 'late', version: '1.0.0', engines: { vscode: '*' },
    main: 'main.js', extensionDependencies: ['late.guest'], activationEvents: ['*'], contributes: { commands: [{ command: 'friend.visit', title: 'Visit' }] } }));
  writeFileSync(join(root, 'main.js'), `const vscode = require('vscode');
exports.activate = () => vscode.commands.registerCommand('friend.visit', () => vscode.commands.executeCommand('guest.hello'));`);
  const h = await launch(t, { ...p, env: { CODE_GPUI_DISABLED_EXTENSIONS: '["late.guest","late.other"]' } }, guest, watcher, root);
  h.send({ type: 'addExtensions', roots: [], ids: ['late.other'] });
  assert.equal((await h.next('extensionsRefused')).reason, 'late.other is no installed extension that is off');
  h.send({ type: 'addExtensions', roots: [], ids: ['late.guest'] });
  const { extensions, inactive } = await h.next('ready');
  assert.deepEqual(inactive, []);
  assert.deepEqual(extensions.map(({ id, root }) => [id, root]).sort(), [['late.friend', 2], ['late.guest', 0], ['late.watcher', 1]]);
  h.send({ type: 'command', id: 'friend.visit', args: [] });
  assert.match((await h.next('message')).text, /^Hello from the guest with 7/);
  await h.stop();
});

test('some extensions have to wait for a restart, and nothing of them stays', async t => {
  const { p, h, report } = await start(t);
  for (const [change, expected] of [
    [manifest => { manifest.contributes.localizations = [{ languageId: 'de' }]; }, 'late.guest has contributes.localizations'],
    [manifest => { manifest.enabledApiProposals = ['speech']; }, 'late.guest has the proposed API speech'],
    [manifest => { manifest.browser = manifest.main; delete manifest.main; }, 'late.guest has a web extension'],
    [manifest => { manifest.name = 'watcher'; }, 'another version'],
    [manifest => { manifest.engines.vscode = '^99.0.0'; }, 'late.guest requires VS Code'],
  ]) {
    h.send({ type: 'addExtensions', roots: [variant(p, change)] });
    const { reason } = await h.next('extensionsRefused');
    assert.ok(reason.startsWith(expected), reason);
  }
  assert.equal((await report()).languages, false);
  h.send({ type: 'addExtensions', roots: [variant(p, () => {})] });
  assert.equal((await h.next('ready')).extensions.length, 2);
  await h.stop();
});

test('with several hosts a new extension runs in the first one', async t => {
  const { p, h, report } = await start(t, {}, resolve('test/late-fixture-web'));
  h.send({ type: 'addExtensions', roots: [variant(p, manifest => { manifest.activationEvents = ['*']; })] });
  await h.next('ready');
  h.send({ type: 'command', id: 'guest.hello', args: [] });
  assert.match((await h.next('message')).text, /^Hello from the guest/);
  assert.equal((await report()).active, true);
  // Extensions of the others can call it.
  h.send({ type: 'command', id: 'web.calls', args: [] });
  assert.match((await h.next('message')).text, /^Hello from the guest/);
  await h.stop();
});

test('every proposed API that is asked for only once is in the list', () => {
  const listed = readFileSync('src/arrivals.mjs', 'utf8'), found = new Set();
  for (const file of readdirSync('src', { recursive: true })) {
    if (!file.endsWith('.mjs')) continue;
    for (const [, name] of readFileSync(join('src', file), 'utf8').matchAll(/enabledApiProposals\??\.includes\('(\w+)'\)/g)) found.add(name);
  }
  // The manifest is read again for each extension.
  assert.deepEqual([...found].filter(name => !listed.includes("'" + name + "'")), ['contribAccessibilityHelpContent']);
});
