import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { setTimeout } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';
import { createGate, readMode, restrict, supportsProvided } from '../src/restricted.mjs';

const drawers = resolve('test/provided-fixture');

/** A window with folders that an extension provides. `ask` is what the app asks for their files. */
async function open(t, folders, { granted = true, more = [], env } = {}) {
  const p = project(t), states = [], changes = [];
  p.env = env?.(p) ?? { CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], granted, folders }) };
  p.handle = event => {
    if (event.type !== 'provided' || event.line.type === 'answer') return false;
    const { scheme, line } = event;
    if (line.type === 'state') states.push([scheme, line.state, ...line.readonly ? [line.why] : []]);
    else changes.push(...line.changes);
    return true;
  };
  const h = await launch(t, p, drawers, ...more);
  let last = 0;
  async function ask(type, path, more = {}, text) {
    const id = ++last;
    h.send({ type: 'provided', scheme: path.split(':')[0], ask: { type, id, path, ...more }, content: text === undefined ? undefined : Buffer.from(text).toString('base64') });
    const { line, content } = await h.next('provided');
    assert.equal(line.id, id);
    if (line.error) throw Object.assign(new Error(line.error.text), { code: line.error.code });
    if (line.bytes === undefined) return line.value;
    const bytes = Buffer.from(content ?? '', 'base64');
    assert.equal(bytes.length, line.bytes);
    return { ...line.value, text: bytes.toString() };
  }
  const run = (name, ...args) => h.send({ type: 'command', id: 'drawers.' + name, args });
  const look = async () => { run('look'); return h.message(); };
  /** What the extension sees as soon as it fits. */
  async function until(fits) {
    for (let left = 40; ; left--) {
      const seen = await look();
      if (fits(seen)) return seen;
      assert.ok(left, JSON.stringify(seen));
      await setTimeout(25);
    }
  }
  return { h, p, ask, run, look, until, states, changes };
}

test('the window hears what extensions call the places of their folders', async t => {
  const { h, run } = await open(t, [{ uri: 'glass:/', name: '/' }, { uri: 'drawer://third/notes', name: 'notes' }, { uri: 'drawer:/', name: 'all' }]);
  const { folders } = await h.next('folderNames');
  const menus = await h.next('menus');
  assert.deepEqual(menus.remote.filter(({ visible }) => visible).map(({ id }) => id), ['drawers.add', 'drawers.open']);
  const rule = { separator: '/', bare: false, skipped: 0, drive: false, home: false };
  assert.deepEqual(folders, [
    { uri: 'glass:/', label: 'Glass${path}', suffix: 'Glass Shelf', ...rule },
    { uri: 'drawer://third/', label: '${authority} drawer${path}', ...rule },
    { uri: 'drawer:/' },
  ]);
  // The tooltip leads to what doesn't work in such a window. The one of the extension needs a proposed API.
  h.send({ type: 'tip', request: 1, of: 'place' });
  const { text } = await h.next('tip');
  assert.match(text.value, /^Editing&nbsp;on&nbsp;Glass&nbsp;Shelf\n\nSome \[features are not available\]\(command:[^)]+\) for resources/);
  // Another folder tells it again, and one from the same place doesn't.
  run('add', 'drawer://thin/');
  const asked = await h.next('workspaceFolders');
  assert.equal(asked.additions[0].path, 'drawer://thin/');
  await h.stop();
});

test('the app reads and writes files of an extension', async t => {
  const { ask, states, changes, h } = await open(t, [{ uri: 'drawer:/', name: '/' }]);
  assert.deepEqual(await ask('list', 'drawer:/'), [['notes', 2], ['.vscode', 2], ['read me.md', 1]]);
  assert.deepEqual(states, [['drawer', 'connected']]);
  const today = await ask('read', 'drawer:/notes/today.txt', { limit: 100 });
  assert.deepEqual([today.text, today.type, today.size], ['Milk\nBread\n', 1, 11]);
  assert.equal((await ask('read', 'drawer:/notes/today.txt', { limit: 3 })).text, undefined);
  assert.equal((await ask('read', 'drawer:/read%20me.md', { limit: 100 })).text, '# Drawers\n');
  assert.equal((await ask('stat', 'drawer:/notes')).type, 2);
  const parts = async (...all) => Promise.all(all.map(async ([at, count]) => (await ask('part', 'drawer:/notes/today.txt', { at, count })).text));
  assert.deepEqual([await parts([0, 4]), await parts([-6, 5]), await parts([5, 99]), await parts([11, 1])], [['Milk'], ['Bread'], ['Bread\n'], ['']]);
  await assert.rejects(ask('part', 'drawer:/notes', { at: 0, count: 1 }), { code: 'EntryIsADirectory' });

  assert.equal((await ask('write', 'drawer:/new/deep/ä.txt', { fresh: true }, 'ä\0')).size, 3);
  assert.equal((await ask('read', 'drawer:/new/deep/%C3%A4.txt', { limit: 100 })).text, 'ä\0');
  await assert.rejects(ask('write', 'drawer:/new/deep/ä.txt', { fresh: true }, ''), { code: 'EntryExists' });
  await assert.rejects(ask('mkdir', 'drawer:/new', { fresh: true }), { code: 'EntryExists' });
  await ask('rename', 'drawer:/new/deep/ä.txt', { to: 'drawer:/old/a.txt' });
  assert.equal((await ask('read', 'drawer:/old/a.txt', { limit: 100 })).text, 'ä\0');
  await ask('delete', 'drawer:/new');
  await assert.rejects(ask('stat', 'drawer:/new/deep'), { code: 'EntryNotFound' });
  assert.ok(changes.some(([type, path]) => type === 2 && path === 'drawer:/new'), JSON.stringify(changes));
  await h.stop();
});

test('nobody can change what is only there to read, or what nobody provides', async t => {
  const { ask, states, h } = await open(t, [{ uri: 'glass:/', name: '/' }]);
  assert.equal((await ask('read', 'glass:/notes/later.txt', { limit: 100 })).text, 'Paint\n');
  for (const [type, more] of [['write', {}], ['mkdir', {}], ['delete', {}], ['rename', { to: 'glass:/b' }], ['copy', { to: 'glass:/b' }]]) {
    await assert.rejects(ask(type, 'glass:/a', more, type === 'write' ? '' : undefined), { code: 'NoPermissions', message: "Unable to modify read-only file 'glass:/a'" }, type);
  }
  await assert.rejects(ask('list', 'nobody:/x'), { message: "ENOPRO: No file system provider found for resource 'nobody:/x'" });
  assert.deepEqual(states, [['glass', 'connected', "Look, but don't touch."], ['nobody', 'missing']]);
  await h.stop();
});

test('files and folders go to another place, also over others', async t => {
  const { ask, look, h } = await open(t, [{ uri: 'drawer:/', name: '/' }, { uri: 'chest:/', name: 'Chest' }]);
  const text = async path => (await ask('read', path, { limit: 100 })).text;
  // One extension copies by itself, and the other only reads and writes.
  for (const scheme of ['drawer', 'chest']) {
    const at = path => scheme + ':/' + path;
    await ask('copy', at('notes'), { to: at('old/notes') });
    assert.deepEqual((await ask('list', at('old/notes'))).map(([name]) => name).sort(), ['later.txt', 'today.txt']);
    assert.equal(await text(at('old/notes/today.txt')), 'Milk\nBread\n');
    await assert.rejects(ask('copy', at('notes/later.txt'), { to: at('old/notes/today.txt') }), { code: 'EntryExists' });
    await assert.rejects(ask('rename', at('notes/later.txt'), { to: at('old/notes/today.txt') }), { code: 'EntryExists' });
    await ask('copy', at('notes/later.txt'), { to: at('old/notes/today.txt'), overwrite: true });
    assert.equal(await text(at('old/notes/today.txt')), 'Paint\n');
    await ask('rename', at('read%20me.md'), { to: at('old/notes'), overwrite: true });
    assert.equal(await text(at('old/notes')), '# Drawers\n');
    await ask('rename', at('old/notes'), { to: at('old/notes') });
    await assert.rejects(ask('copy', at('notes'), { to: at('notes/deep/notes') }), /source '\/notes' is parent of target/);
    await assert.rejects(ask('rename', at('notes/later.txt'), { to: at('notes'), overwrite: true }), /replace the folder it is contained in/);
    await assert.rejects(ask('copy', at('gone'), { to: at('old/notes'), overwrite: true }), { code: 'EntryNotFound' });
    assert.equal(await text(at('old/notes')), '# Drawers\n');
  }
  assert.deepEqual((await look()).copies, [['chest:/notes', 'chest:/old/notes'], ['chest:/notes/later.txt', 'chest:/old/notes/today.txt']]);

  await ask('write', 'drawer:/kept.lock', { fresh: true }, 'a');
  assert.equal((await ask('stat', 'drawer:/kept.lock')).permissions, 1);
  await assert.rejects(ask('write', 'drawer:/kept.lock', {}, 'b'), { code: 'NoPermissions', message: "Unable to modify read-only file '/kept.lock'" });
  await assert.rejects(ask('delete', 'drawer:/kept.lock'), { code: 'NoPermissions' });
  await h.stop();
});

test('each of several folders has settings of its own', async t => {
  const { ask, run, until, changes, h } = await open(t, [{ uri: 'drawer:/', name: '/' }, { uri: 'drawer://two/notes', name: 'Two' }]);
  await ask('write', 'drawer://two/notes/.vscode/settings.json', {}, '{ "drawers.label": "ash" }');
  let seen = await until(({ labels }) => labels[1] === 'ash');
  assert.deepEqual([seen.label, seen.labels], ['none', ['oak', 'ash']]);
  run('label', 'drawer://two/notes/today.txt', 'elm');
  assert.equal((await h.told()).text, 'done');
  seen = await until(({ labels }) => labels[1] === 'elm');
  assert.deepEqual(seen.labels, ['oak', 'elm']);
  assert.match((await ask('read', 'drawer://two/notes/.vscode/settings.json', { limit: 100 })).text, /"elm"/);

  // The other folder is the first one now.
  h.send({ type: 'workspaceChanged', revision: 1, folders: [{ path: 'drawer://two/notes', name: 'Two' }, { path: 'glass:/', name: 'Glass' }] });
  seen = await until(({ labels }) => labels?.[0] === 'elm' && labels[1] === 'oak');
  assert.equal(changes.length, changes.filter(([, path]) => path.startsWith('drawer:')).length);
  await h.stop();
});

test('extensions see the folder with its settings, and the window hears what changes', async t => {
  const { ask, run, until, states, changes, h } = await open(t, [{ uri: 'drawer:/', name: '/' }]);
  await ask('watch', 'drawer:/', { wanted: [{ path: 'drawer:/', recursive: true, excludes: ['**/out'] }] });
  let seen = await until(({ label }) => label !== 'none');
  assert.deepEqual([seen.name, seen.trusted, seen.folders, seen.label], ['/', true, [['drawer:/', '/', 0]], 'oak']);
  assert.ok(seen.watched.some(({ uri, recursive, excludes }) => uri === 'drawer:/' && recursive && excludes[0] === '**/out'), JSON.stringify(seen.watched));
  run('change', 'drawer:/.vscode/settings.json', '{ "drawers.label": "pine" }');
  seen = await until(({ label }) => label !== 'oak');
  assert.equal(seen.label, 'pine');
  assert.ok(changes.some(([type, path]) => type === 0 && path === 'drawer:/.vscode/settings.json'));

  run('leave');
  await until(() => states.length > 1);
  await assert.rejects(ask('list', 'drawer:/'), { message: /^ENOPRO: / });
  run('return');
  await until(() => states.length > 2);
  assert.deepEqual(states.map(([, state]) => state), ['connected', 'missing', 'connected']);
  assert.equal((await ask('list', 'drawer:/')).length, 3);
  await h.stop();
});

test('open files of the folder are files, and folders come and go', async t => {
  const { h, run, look } = await open(t, [{ uri: 'drawer:/', name: '/' }]);
  h.send({ type: 'document', path: 'drawer:/notes/today.txt', languageId: 'plaintext', version: 1, text: 'Milk', activePosition: { line: 0, character: 0 }, anchor: { line: 0, character: 0 }, dirty: false, isActive: true });
  assert.deepEqual((await look()).open, ['drawer:/notes/today.txt']);

  run('open', 'glass:/notes', { forceNewWindow: true });
  const { type: _, requestId: __, ...wanted } = await h.next('window');
  assert.deepEqual(wanted, { op: 'open', paths: ['glass:/notes'], files: [], place: 'new' });

  run('add', 'glass:/notes', 'Shop');
  const edit = await h.next('workspaceFolders');
  assert.deepEqual([edit.index, edit.deleteCount, edit.additions], [1, 0, [{ path: 'glass:/notes', name: 'Shop' }]]);
  h.send({ type: 'workspaceChanged', revision: 1, folders: [{ path: 'drawer:/', name: '/' }, { path: 'glass:/notes', name: 'Shop' }] });
  h.send({ type: 'result', requestId: edit.requestId, ok: true });
  const said = [await h.told(), await h.told()].map(({ text }) => text).sort();
  assert.deepEqual(said, ['true', '{"added":["glass:/notes"],"removed":[]}'].sort());
  assert.deepEqual((await look()).folders, [['drawer:/', '/', 0], ['glass:/notes', 'Shop', 1]]);
  await h.stop();
});

test('folders of this computer and of an extension are in one workspace', async t => {
  const env = ({ root }) => {
    mkdirSync(join(root, '.vscode'));
    writeFileSync(join(root, '.vscode', 'settings.json'), '{ "drawers.label": "birch" }');
    return { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([{ path: 'drawer:/', name: 'All' }, { path: root, name: 'Here' }, { path: 'glass:/', name: 'Glass' }]) };
  };
  const { h, p, ask, run, until, look, changes } = await open(t, undefined, { env });
  const here = pathToFileURL(p.root).toString().toLowerCase();
  const known = ({ folders }) => folders.map(([uri, ...rest]) => [uri.replace('%3A', ':').toLowerCase(), ...rest]);
  assert.equal((await ask('read', 'drawer:/notes/today.txt', { limit: 100 })).text, 'Milk\nBread\n');
  let seen = await until(({ labels }) => labels[0] !== 'none' && labels[2] !== 'none');
  assert.deepEqual([seen.name, seen.label, seen.labels], ['Untitled (Workspace)', 'none', ['oak', 'birch', 'oak']]);
  assert.deepEqual(known(seen), [['drawer:/', 'All', 0], [here, 'Here', 1], ['glass:/', 'Glass', 2]]);
  // The place in the status bar stays that of this computer.
  assert.deepEqual((await h.next('menus')).remote.filter(({ visible }) => visible).map(({ id }) => id), ['drawers.open', 'drawers.add']);

  // Each folder keeps its settings where it is.
  for (const [file, name] of [['drawer:/notes/today.txt', 'elm'], [pathToFileURL(join(p.root, 'a.txt')).toString(), 'ash']]) {
    run('label', file, name);
    assert.equal((await h.told()).text, 'done');
  }
  seen = await until(({ labels }) => labels[0] === 'elm' && labels[1] === 'ash');
  assert.deepEqual(seen.labels, ['elm', 'ash', 'oak']);
  assert.match(readFileSync(join(p.root, '.vscode', 'settings.json'), 'utf8'), /"ash"/);
  assert.match((await ask('read', 'drawer:/.vscode/settings.json', { limit: 100 })).text, /"elm"/);
  assert.ok(changes.every(([, path]) => path.startsWith('drawer:')));

  // One folder alone has the settings of the workspace.
  h.send({ type: 'workspaceChanged', revision: 1, folders: [{ path: p.root, name: 'Here' }] });
  assert.equal((await h.told()).text, '{"added":[],"removed":["drawer:/","glass:/"]}');
  seen = await look();
  assert.deepEqual([seen.name, seen.label, seen.labels], ['Here', 'ash', ['ash']]);
  h.send({ type: 'workspaceChanged', revision: 2, folders: [{ path: p.root, name: 'Here' }, { path: 'drawer:/', name: 'All' }] });
  assert.equal((await h.told()).text, '{"added":["drawer:/"],"removed":[]}');
  seen = await until(({ labels }) => labels[1] !== 'none');
  assert.deepEqual([seen.label, seen.labels], ['none', ['ash', 'elm']]);
  await h.stop();
});

/** Ask as the window does. The files of this computer are its own matter. */
function searching(h) {
  let last = 0;
  async function finish(question, kind) {
    h.send({ ...question, id: ++last });
    const { id, type, ...end } = await h.next('searchedThere');
    assert.equal(id, last);
    const found = [];
    while (h.pendingTypes().includes(kind)) found.push(await h.next(kind));
    return { ...end, found };
  }
  const query = { pattern: { pattern: 'read' }, include: '', exclude: '', open: [], most: 100 };
  return {
    text: async more => {
      const { found, ...end } = await finish({ type: 'searchThere', query: { ...query, ...more } }, 'foundThere');
      return { ...end, files: found.map(({ path }) => path).sort(), lines: found.flatMap(({ lines }) => lines) };
    },
    names: async () => {
      const { found, ...end } = await finish({ type: 'listThere' }, 'namesThere');
      return { ...end, files: found.flatMap(({ paths }) => paths).sort() };
    },
  };
}

test('an extension can search in the folder that it provides', async t => {
  const { h, run } = await open(t, [{ uri: 'drawer:/', name: '/' }]);
  const { text, names } = searching(h);
  const bread = await text();
  assert.deepEqual(bread, { files: ['drawer:/notes/today.txt'], lines: [{ text: 'Bread', found: [[1, 1, 1, 5, 0, 1, 0, 5]] }], paths: [], unable: [], limited: false, notes: [] });
  const files = async more => (await text({ pattern: { pattern: 'i' }, ...more })).files;
  assert.deepEqual(await files(), ['drawer:/.vscode/settings.json', 'drawer:/notes/later.txt', 'drawer:/notes/today.txt']);
  assert.deepEqual(await files({ include: '*.txt', exclude: 'later*' }), ['drawer:/notes/today.txt']);
  assert.deepEqual(await files({ include: './notes' }), ['drawer:/notes/later.txt', 'drawer:/notes/today.txt']);
  assert.deepEqual(await files({ pattern: { pattern: '^P.+t$', isRegExp: true, isCaseSensitive: true } }), ['drawer:/notes/later.txt']);
  assert.equal((await text({ pattern: { pattern: 'i' }, most: 1 })).limited, true);
  // Open files are for the window. It gets what the search says about them.
  const shown = ['drawer:/notes/today.txt', 'drawer:/read%20me.md'];
  assert.deepEqual((await text({ open: shown, include: '*.md' })).paths, ['drawer:/read%20me.md']);
  assert.deepEqual((await text({ open: shown, onlyOpen: true })).files, []);
  assert.equal((await text({ pattern: { pattern: 'stuck' } })).error, 'This drawer is stuck.');

  const all = ['drawer:/.vscode/settings.json', 'drawer:/notes/later.txt', 'drawer:/notes/today.txt', 'drawer:/read%20me.md'];
  assert.deepEqual(await names(), { files: all, unable: [] });
  run('find');
  assert.deepEqual(await h.message(), ['drawer:/notes/later.txt', 'drawer:/notes/today.txt']);
  await h.stop();
});

test('a search tells where nobody can search, and finds the rest', async t => {
  const env = ({ root }) => {
    writeFileSync(join(root, 'here.txt'), 'Read\n');
    return { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([{ path: 'drawer:/', name: 'All' }, { path: root, name: 'Here' }, { path: 'glass:/', name: 'Glass' }]) };
  };
  const { h, p, run } = await open(t, undefined, { env });
  const { text, names } = searching(h);
  for (let turn = 0; turn < 2; turn++) {
    const { files, unable } = await text({ open: ['glass:/notes/today.txt'] });
    assert.deepEqual([files, unable], [['drawer:/notes/today.txt'], ['glass']]);
  }
  assert.deepEqual((await text({ include: './Here' })).unable, []);
  assert.deepEqual((await names()).unable, ['glass']);
  // Extensions find files in all folders with one question.
  run('find');
  const here = pathToFileURL(join(p.root, 'here.txt')).toString().toLowerCase();
  assert.deepEqual((await h.message()).map(uri => uri.replace('%3A', ':').toLowerCase()), ['drawer:/notes/later.txt', 'drawer:/notes/today.txt', here]);
  // They can come later, and go.
  run('leave');
  assert.deepEqual((await text({ include: './All' })).unable, ['drawer']);
  run('return');
  assert.deepEqual((await text({ include: './All' })).files, ['drawer:/notes/today.txt']);
  await h.stop();
});

test('trust counts for all folders of a workspace, wherever they are', async t => {
  const env = ({ root }) => {
    mkdirSync(join(root, '.vscode'));
    writeFileSync(join(root, '.vscode', 'settings.json'), '{ "drawers.label": "birch" }');
    return { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([{ path: root, name: 'Here' }, { path: 'drawer:/', name: 'All' }]), CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [] }) };
  };
  const { h, ask, look, until } = await open(t, undefined, { env });
  assert.equal((await ask('list', 'drawer:/')).length, 3);
  let seen = await look();
  assert.deepEqual([seen.trusted, seen.labels], [false, ['none', 'none']]);
  h.send({ type: 'trusted' });
  seen = await until(({ labels }) => labels[1] !== 'none');
  assert.deepEqual([seen.trusted, seen.labels], [true, ['birch', 'oak']]);
  await h.stop();
});

test('without trust the settings of the folder stay unread', async t => {
  const { look, until, ask, h } = await open(t, [{ uri: 'drawer:/', name: '/' }], { granted: false });
  await ask('list', 'drawer:/');
  let seen = await look();
  assert.deepEqual([seen.trusted, seen.label], [false, 'none']);
  h.send({ type: 'trusted' });
  seen = await until(({ label }) => label !== 'none');
  assert.deepEqual([seen.trusted, seen.label], [true, 'oak']);
  await h.stop();
});

test('an extension that needs a disk stays off', async t => {
  const level = virtualWorkspaces => supportsProvided({ capabilities: { virtualWorkspaces } });
  assert.deepEqual([true, false, undefined, 'limited', { supported: false }, { supported: 'limited' }, { supported: 'no' }].map(level), [true, false, true, true, false, 'limited', true]);
  const item = (name, virtualWorkspaces, more) => ({ rootIndex: 0, label: text => text, info: { id: 'test.' + name },
    description: { name, publisher: 'test', main: 'a.js', capabilities: { virtualWorkspaces }, ...more } });
  const items = [item('any'), item('disk', { supported: false, description: 'It needs a disk.' }), item('after', true, { extensionDependencies: ['test.disk'] })];
  const mode = more => readMode(JSON.stringify({ support: {}, inside: [], folders: [], ...more }));
  assert.deepEqual(Object.fromEntries(restrict(items, mode({ granted: true }))), {
    'test.disk': { off: 'virtual', text: 'It needs a disk.' }, 'test.after': { off: 'dependency', by: 'test.disk' },
  });
  assert.deepEqual(Object.fromEntries(restrict(items, mode({ granted: true, wishes: { 'Test.Disk': true, 'test.any': false } }))), { 'test.any': { off: 'virtual', text: undefined } });
  assert.equal(restrict(items, mode({})).get('test.any').off, 'trust');
  for (const folders of [{}, ['a'], [{ uri: 'a:/' }]]) assert.throws(() => mode({ folders }));
  assert.throws(() => mode({ remote: 'test+box' }));
  const said = [], gate = createGate(mode({ granted: true }), { send: ({ text }) => said.push(text) });
  assert.throws(() => gate.refuse('terminals'), /can't start a shell in a virtual folder yet/);
  assert.throws(() => gate.refuse('ports'), /can't forward ports in a virtual folder yet/);
  assert.deepEqual(['tasks', 'debug', 'tests', 'terminals', 'ports'].map(gate.closes), [false, false, false, true, true]);
  // Trust that comes later opens them for the next host.
  const early = mode({}), closed = createGate(early, { send: ({ text }) => said.push(text) });
  assert.throws(() => closed.refuse('tasks'), /can't run tasks in Restricted Mode\.$/);
  early.granted = true;
  assert.throws(() => closed.refuse('tasks'), /restart the extensions first/);

  const root = join(project(t).dir, 'disk');
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({ name: 'disk', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.90.0' },
    main: './a.js', activationEvents: ['*'], capabilities: { virtualWorkspaces: false } }));
  writeFileSync(join(root, 'a.js'), "exports.activate = () => { throw new Error('It runs.'); };");
  const { h } = await open(t, [{ uri: 'drawer:/', name: '/' }], { more: [root] });
  assert.deepEqual(h.ready.extensions.map(({ id }) => id), ['test.drawers']);
  assert.equal(h.ready.inactive.find(({ id }) => id === 'test.disk').restricted.off, 'virtual');
  await h.stop();
});

test('files of such a folder can be dropped into a text and on a view', async t => {
  const { h } = await open(t, [{ uri: 'drawer:/', name: '/' }], { more: [resolve('test/drop-fixture'), resolve('test/tree-drag-fixture')] });
  const at = character => ({ line: 0, character }), path = 'drawer:/draw.js', later = 'drawer:/notes/later.txt', today = 'drawer:/notes/today.txt';
  const doc = { type: 'document', path, languageId: 'javascript', version: 1, text: 'x', activePosition: at(0), anchor: at(0), active: true, dirty: false };
  h.send(doc);
  const drop = { type: 'dropFiles', path, version: 1, position: at(1), chooses: true };
  // The extension reads the bytes, and finds each file by its address.
  h.send({ ...drop, paths: [later, today] });
  const edit = await h.next('edit');
  assert.equal(edit.path, path);
  assert.equal(edit.text, '// dropped\nx[1] later.txt:80,today.txt:77');
  h.result(edit);
  await h.next('transferChoices');
  h.send({ ...doc, version: 2 });
  h.send({ type: 'changeTransfer', path, version: 2 });
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(item => item.label), ['Insert file info', 'Insert Relative Paths', 'Insert Uris', 'Configure preferred drop action...']);
  h.result(pick, null, false);
  const ways = [['relative', 'xnotes/later.txt notes/today.txt'], ['absolute', `x${later} ${today}`]];
  for (const [way, text] of ways) {
    h.send({ ...drop, version: 2, paths: [later, today], preferences: ['uri.path.' + way] });
    const edit = await h.next('edit');
    assert.equal(edit.text, text);
    h.result(edit);
    await h.next('transferChoices');
  }
  // Files of other places don't belong to this window.
  for (const other of ['glass:/notes/today.txt', 'vscode-remote://box/a.txt', 'https://code-gpui.invalid/a.txt']) h.send({ ...drop, version: 2, paths: [other] });

  const open_ = async id => {
    h.command(id + '.focus');
    for (;;) {
      const { tree } = await h.next('tree');
      if (tree.id === id && tree.rows.length) return tree;
    }
  };
  const give = (tree, inside) => h.send({ type: 'treeAction', action: 'dropFiles', id: tree.id, version: tree.version, handle: tree.rows[1].handle, paths: [later], inside });
  give(await open_('demo.Drag'), false);
  assert.deepEqual(await h.message(), { place: 'target', files: [{ name: 'later.txt', type: 'text/plain', text: 'Paint\n' }] });
  give(await open_('demo.Receive'), true);
  assert.deepEqual((await h.message()).data, [['text/uri-list', later]]);
  await h.stop();
});

const editors = resolve('../examples/custom-editors');
/** The page that an extension shows for a file, and what it shows. */
async function page(h, path) {
  const panel = await h.next('panel');
  assert.deepEqual([panel.custom.path, panel.custom.compared], [path, undefined]);
  const post = message => h.send({ type: 'webviewMessage', id: panel.id, message });
  post({ type: 'ready' });
  return { id: panel.id, post, custom: panel.custom, shown: (await h.next('postMessage')).message };
}

test('an editor of another extension keeps the bytes of a file in such a folder', async t => {
  const folders = [{ uri: 'drawer:/', name: '/' }], path = 'drawer:/notes/data.bytegrid', copy = 'drawer:/notes/copy.bytegrid';
  const { h, p, ask } = await open(t, folders, { more: [editors] });
  const text = async path => (await ask('read', path, { limit: 100 })).text;
  await ask('write', path, { fresh: true }, 'AB');
  // Before the window has told what it keeps, there is no copy that it could lose.
  h.send({ type: 'openEditor', path, auto: true, readError: 'Binary' });
  const first = await page(h, path);
  assert.deepEqual([first.custom.binary, first.shown.bytes], [true, [65, 66]]);
  first.post({ type: 'edit', index: 0, value: 67 });
  assert.equal((await h.next('customState')).dirty, true);
  h.send({ type: 'customRecovery', drafts: [] });
  const kept = await h.next('customBackup'), { draft } = kept;
  // Nobody knows how such a folder counts changes.
  assert.deepEqual([draft.path, draft.stamp, draft.local], [path, '', true]);
  assert.equal(await text(path), 'AB');
  h.result(kept);
  h.send({ type: 'customAction', id: first.id, action: 'save' });
  assert.equal((await h.next('customState')).dirty, false);
  assert.equal(await text(path), 'CB');

  // Save As stays there, and the new page takes the place of the old one.
  first.post({ type: 'edit', index: 1, value: 68 });
  const { revision } = await h.next('customState');
  h.result(await h.next('customBackup'));
  await h.next('postMessage');
  await h.next('postMessage');
  h.send({ type: 'customAction', id: first.id, action: 'saveAs', destination: copy, revision });
  const second = await page(h, copy);
  assert.deepEqual(second.shown.bytes, [67, 68]);
  h.result(await h.next('customSavedAs'));
  assert.equal((await h.next('customState')).close, true);
  assert.deepEqual([await text(path), await text(copy)], ['CB', 'CD']);
  h.send({ type: 'dispose', id: first.id });

  // What is not saved comes back with the next start.
  second.post({ type: 'edit', index: 0, value: 69 });
  assert.equal((await h.next('customState')).dirty, true);
  const last = await h.next('customBackup');
  h.result(last);
  await h.stop();
  const next = await launch(t, p, drawers, editors);
  next.send({ type: 'customRecovery', drafts: [last.draft] });
  const back = await page(next, copy);
  assert.deepEqual([back.custom.restored, back.shown.bytes], [true, [69, 68]]);
  await next.stop();
});

test('the pages of an extension show texts of such a folder, also two beside each other', async t => {
  const { h, ask } = await open(t, [{ uri: 'drawer:/', name: '/' }], { more: [editors] });
  const [path, other] = ['drawer:/notes/a.checklist', 'drawer:/notes/b.checklist'];
  await ask('write', path, { fresh: true }, '- [ ] first\n');
  await ask('write', other, { fresh: true }, '- [x] second\n');
  h.send({ type: 'document', path, language: 'plaintext', text: '- [ ] first\n', version: 1, active: true });
  h.send({ type: 'openEditor', path, auto: true });
  const { custom, shown } = await page(h, path);
  assert.deepEqual([custom.binary, shown.items], [false, [{ index: 0, checked: false, label: 'first' }]]);

  h.send({ type: 'compareCustom', id: 'pair', viewType: 'sample.checklist', original: other, modified: path });
  const sides = [await h.next('panel'), await h.next('panel')].sort((a, b) => a.custom.compared.side - b.custom.compared.side);
  assert.deepEqual(sides.map(({ custom }) => custom.path), [other, path]);
  const labels = [];
  for (const { id } of sides) {
    h.send({ type: 'webviewMessage', id, message: { type: 'ready' } });
    labels.push((await h.next('postMessage')).message.items[0].label);
  }
  assert.deepEqual(labels, ['second', 'first']);
  await h.stop();
});

test('the letters of a file in such a folder tell its encoding', async t => {
  const { h, ask } = await open(t, [{ uri: 'drawer:/', name: '/' }]);
  const guess = async path => {
    h.send({ type: 'guessEncoding', path });
    const answer = await h.next('guessedEncoding');
    assert.equal(answer.path, path);
    return answer.encoding;
  };
  await ask('write', 'drawer:/wide.txt', { fresh: true }, 'p\0l\0a\0i\0n\0');
  await ask('write', 'drawer:/russian.txt', { fresh: true }, 'Это простой текст на русском языке. ');
  assert.deepEqual([await guess('drawer:/wide.txt'), await guess('drawer:/russian.txt'), await guess('drawer:/none.txt')], ['utf16le', 'utf8', undefined]);
  await h.stop();
});

test('a notebook of such a folder opens, is saved there, and goes along with its file', async t => {
  const { h, p, ask } = await open(t, [{ uri: 'drawer:/', name: '/' }], { more: [resolve('../examples/notebook-extension')] });
  const path = 'drawer:/plans/my%20plan.gpnb', cells = (...texts) => JSON.stringify({ cells: texts.map(text => ({ language: 'plaintext', text })) });
  const texts = async path => JSON.parse((await ask('read', path, { limit: 1000 })).text).cells.map(cell => cell.text);
  await ask('write', path, { fresh: true }, cells('one', 'two'));
  const next = async (...ops) => {
    const { event } = await h.next('notebook');
    assert.ok(ops.includes(event.op), JSON.stringify(event));
    return event;
  };
  h.send({ type: 'notebook', op: 'open', path });
  const book = await next('opened'), { id } = book;
  const send = (op, more) => h.send({ type: 'notebook', id, op, ...more });
  assert.deepEqual([book.path, book.untitledUri, book.dirty, book.cells.map(cell => cell.text)], [path, undefined, false, ['one', 'two']]);
  send('text', { handle: 1, text: 'too' });
  send('save');
  assert.equal((await next('saved')).clean, true);
  assert.deepEqual(await texts(path), ['one', 'too']);

  // Somebody else is faster.
  await ask('write', path, {}, cells('theirs'));
  send('text', { handle: 0, text: 'mine' });
  send('save');
  assert.equal((await next('failed')).newer, true);
  assert.deepEqual(await texts(path), ['theirs']);
  send('save', { overwrite: true });
  assert.equal((await next('saved')).clean, true);
  assert.deepEqual(await texts(path), ['mine', 'too']);

  // Its file gets another name. The window says so.
  const moved = 'drawer:/later.gpnb';
  await ask('rename', path, { to: moved });
  send('move', { path: moved });
  const told = await next('moved');
  assert.deepEqual([told.path, told.title], [moved, 'later.gpnb']);
  send('text', { handle: 0, text: 'still mine' });
  send('save');
  assert.equal((await next('saved')).clean, true);
  assert.deepEqual(await texts(moved), ['still mine', 'too']);

  // A copy takes its place. Files that are there already stay.
  const taken = 'drawer:/taken.gpnb', copy = 'drawer:/new/copy.gpnb';
  await ask('write', taken, { fresh: true }, cells('taken'));
  send('saveAs', { path: taken });
  assert.match((await next('failed')).message, /already exists/);
  assert.deepEqual(await texts(taken), ['taken']);
  send('saveAs', { path: copy });
  const second = await next('opened');
  assert.deepEqual([second.path, second.source.id, second.source.unchanged], [copy, id, true]);
  assert.deepEqual(await texts(copy), ['still mine', 'too']);
  send('close');

  // What is not saved comes back at the next start.
  h.send({ type: 'notebook', id: second.id, op: 'text', handle: 0, text: 'not saved' });
  const file = join(p.dir, 'session/notebooks/copy.part');
  h.send({ type: 'notebook', id: second.id, op: 'draft', count: 1, file });
  assert.equal((await next('drafted')).file, file);
  await h.stop();
  const again = await launch(t, p, drawers, resolve('../examples/notebook-extension'));
  again.send({ type: 'notebook', op: 'drafts', files: [{ uri: copy, file }] });
  again.send({ type: 'notebook', op: 'open', path: file, page: true });
  const { event } = await again.next('notebook');
  assert.deepEqual([event.op, event.path, event.dirty, event.cells.map(cell => cell.text)], ['opened', copy, true, ['not saved', 'too']]);
  await again.stop();
});

test('snippets in the folder of an extension count, and know its paths', async t => {
  const { h, ask } = await open(t, [{ uri: 'drawer://third/', name: 'third' }]);
  const show = path => h.send({ type: 'document', path, version: 1, languageId: 'rust', explicitLanguage: true, text: '',
    anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 0 }, dirty: false, active: true });
  show('drawer://third/notes/today.rs');
  const body = '$TM_FILEPATH\n$TM_DIRECTORY_BASE\n$RELATIVE_FILEPATH\n$WORKSPACE_NAME\n$WORKSPACE_FOLDER';
  const text = JSON.stringify({ Where: { prefix: 'where', body } });
  await ask('write', 'drawer://third/.vscode/team.code-snippets', { create: true }, text);
  for (let left = 40; ; left--) {
    h.command('editor.action.showSnippets');
    const pick = await h.next('pick').catch(() => undefined);
    const row = pick?.items.findIndex(({ label }) => label === 'where') ?? -1;
    if (row < 0) {
      if (pick) h.result(pick, null, false);
      assert.ok(left);
      await setTimeout(50);
      continue;
    }
    h.result(pick, row);
    break;
  }
  const edit = await h.next('edit');
  assert.equal(edit.text, 'third drawer/notes/today.rs\nnotes\nnotes/today.rs\n\nthird drawer/');
  h.result(edit, null, false);
  await h.stop();
});
