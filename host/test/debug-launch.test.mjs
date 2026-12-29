import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import nodePath, { join, resolve, win32 } from 'node:path';
import { placeOf } from '../src/debug/script-place.mjs';
import { fileUri, launch, project } from './helpers.mjs';

const config = (name, more) => ({ name, type: 'threaded', request: 'launch', ...more });

async function setup(t, content, { settings = {}, user, fixture = 'thread-debug' } = {}) {
  const p = project(t);
  if (user) {
    mkdirSync(join(p.dir, 'state'), { recursive: true });
    writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(user));
  }
  const file = join(p.root, '.vscode', 'launch.json');
  mkdirSync(join(p.root, '.vscode'));
  if (content) writeFileSync(file, typeof content === 'string' ? content : JSON.stringify(content));
  writeFileSync(join(p.root, '.vscode', 'settings.json'), JSON.stringify(settings));
  const h = await launch(t, p, resolve('test/' + fixture));
  const action = (action, data) => h.send({ type: 'debug', action, ...data });
  const until = async (kind, check = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind && check(update)) return update;
    }
  };
  const isRunning = () => until('state', u => u.status === 'running');
  return { h, p, file, folder: fileUri(p.root), action, until, isRunning };
}

const rows = ({ items }) => items.map(({ group, label }) => [group, label]);

test('presentation hides, groups and orders what can be started', async t => {
  const own = process.platform === 'win32' ? 'windows' : process.platform === 'darwin' ? 'osx' : 'linux';
  const { h, action, until, isRunning } = await setup(t, {
    configurations: [
      config('Plain'), config('Late', { presentation: { group: 'b', order: 2 } }),
      config('Early', { presentation: { group: 'b', order: 1 } }), config('Part', { presentation: { hidden: true } }),
      config('Other', { presentation: { group: 'a' } }), config('Here', { [own]: { presentation: { hidden: true } } }),
      // Only the order depends on the system.
      config('First', { presentation: { group: 'b', order: 9 }, [own]: { presentation: { order: 0 } } }),
    ],
    compounds: [
      { name: 'Both', configurations: ['Part', 'Plain'], presentation: { group: 'a', order: 1 } },
      { name: 'Secret', configurations: ['Part'], presentation: { hidden: true } },
    ],
  });
  action('launch');
  assert.equal((await until('launch')).launch.name, 'Both');
  action('start', { browses: true });
  const picker = await h.next('pick');
  assert.deepEqual(rows(picker).filter(([group]) => group === 'launch.json').map(([, label]) => label), ['Both', 'Other', 'First', 'Early', 'Late', 'Plain']);
  h.result(picker, 0);
  assert.equal((await until('launch')).launch.name, 'Both');
  const { sessions } = await until('sessions', u => u.sessions.length === 2);
  assert.deepEqual(sessions.map(session => session.name).sort(), ['Part', 'Plain']);
  await isRunning();
  await h.stop();
});

test('mistakes in launch.json lose only what is around them, and names stay apart', async t => {
  const own = process.platform === 'win32' ? 'linux' : 'windows';
  const { h, action, until, isRunning } = await setup(t, `{
    // A comma is missing.
    "configurations": [${JSON.stringify(config('One'))} ${JSON.stringify(config('Two', { [own]: { presentation: { hidden: true } } }))},
      null, 7, { "type": "threaded" }, ${JSON.stringify(config('One'))}, { "name": "Odd", "request": "launch" }],
    "compounds": [null, { "name": "None" }, { "name": "Empty", "configurations": [] },
      { "name": "Twice", "configurations": ["One (1)", "One (1)", "Twice"] }],
  `);
  action('start', { browses: true });
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.slice(0, 5).map(item => item.label), ['One', 'Two', 'One (1)', 'Odd', 'Twice']);
  h.result(picker, 3);
  assert.equal((await h.next('error')).text, "Missing property 'type' for the chosen launch configuration.");
  action('start', { browses: true });
  h.result(await h.next('pick'), 4);
  const { sessions } = await until('sessions', u => u.sessions.length === 2);
  assert.ok(sessions.every(session => session.name.startsWith('One (1)')));
  await isRunning();
  await h.stop("Error: Missing property 'type' for the chosen launch configuration.");
});

for (const [wrong, text] of [
  [{ request: 'run' }, "Attribute 'request' has an unsupported value 'run' in the chosen debug configuration."],
  [{ request: undefined }, "Attribute 'request' is missing from the chosen debug configuration."],
  [{ type: 'other' }, "Configured debug type 'other' is not supported."],
]) {
  test('a configuration that cannot start says why: ' + text, async t => {
    const { h, folder, action } = await setup(t, { configurations: [config('Wrong', wrong)] });
    action('start', { wanted: { name: 'Wrong', folder } });
    assert.equal((await h.next('error')).text, text);
    await h.stop('Error: ' + text);
  });
}

test('the settings of the user have configurations for every folder', async t => {
  const { h, action, until, isRunning } = await setup(t, { configurations: [config('Here')] }, {
    user: { launch: { configurations: [config('Mine')] } },
  });
  action('launch', { recent: { name: 'Mine', folder: 'user' } });
  assert.deepEqual((await until('launch')).launch, { name: 'Mine', folder: 'user', type: 'threaded' });
  action('start', { browses: true });
  const picker = await h.next('pick');
  assert.deepEqual(rows(picker).slice(0, 2), [['Most Recent', 'Mine'], ['launch.json', 'Here']]);
  h.result(picker, 0);
  await isRunning();
  await h.stop();
});

test('the providers of a new type follow when another one changes the type', async t => {
  const { h, action, until, isRunning } = await setup(t, { configurations: [config('Old', { type: 'older' })] });
  action('start');
  const { sessions } = await until('sessions', u => u.sessions.length === 1);
  assert.equal(sessions[0].name, 'Old, resolved');
  await isRunning();
  await h.stop();
});

test('the last choice is offered first, and the shown one starts without a question', async t => {
  const { h, folder, action, until, isRunning, file } = await setup(t, { configurations: [config('One'), config('Two'), config('Three')] });
  action('launch', { recent: { name: 'Two', folder } });
  assert.deepEqual((await until('launch')).launch, { name: 'Two', folder, type: 'threaded' });
  action('start', { browses: true, query: 't' });
  const picker = await h.next('pick');
  assert.equal(picker.initialValue, 't');
  assert.deepEqual(rows(picker), [['Most Recent', 'Two'], ['launch.json', 'One'], ['launch.json', 'Three'],
    ['contributed', 'Threaded…'], ['configure', 'Add Configuration…']]);
  h.result(picker, 2);
  assert.equal((await until('launch')).launch.name, 'Three');
  await isRunning();
  action('stop');
  await until('state', u => u.status === 'idle');
  action('start', { wanted: { name: 'One', folder } });
  assert.equal((await until('launch')).launch.name, 'One');
  await isRunning();
  action('stop');
  await until('state', u => u.status === 'idle');
  // F5 starts the last one again, also when the wanted one is gone.
  for (const [recent, wanted] of [['One', undefined], ['Three', { name: 'Gone', folder }]]) {
    action('launch', { recent: { name: recent, folder } });
    await until('launch');
    action('start', { wanted });
    assert.equal((await until('launch')).launch.name, recent);
    const { sessions } = await until('sessions', u => u.sessions[0]?.status === 'running');
    assert.deepEqual(sessions.map(session => session.name), [recent]);
    action('stop');
    await until('state', u => u.status === 'idle');
  }
  writeFileSync(file, JSON.stringify({ configurations: [config('New')] }));
  h.send({ type: 'save', path: file });
  assert.equal((await until('launch')).launch.name, 'New');
  writeFileSync(file, '{');
  h.send({ type: 'save', path: file });
  assert.equal((await until('launch')).launch, undefined);
  await h.stop();
});

test('the title chooses without a start, and a debugger can find configurations itself', async t => {
  const { h, p, action, until, isRunning } = await setup(t, { configurations: [config('One'), config('Two')] });
  action('chooseLaunch');
  h.result(await h.next('pick'), 1);
  assert.equal((await until('launch')).launch.name, 'Two');
  action('chooseLaunch');
  const picker = await h.next('pick');
  assert.deepEqual(picker.items[0].group, 'Most Recent');
  h.result(picker, picker.items.findIndex(item => item.label === 'Threaded…'));
  const found = await h.next('pick');
  assert.equal(found.placeholder, 'Select Launch Configuration');
  const name = 'Found in ' + p.root.split(/[\\/]/).at(-1);
  assert.deepEqual(found.items.map(item => item.label), [name]);
  h.result(found, 0);
  const { sessions } = await until('sessions', u => u.sessions.length === 1);
  assert.equal(sessions[0].name, name);
  await isRunning();
  action('launch');
  assert.equal((await until('launch')).launch.name, 'Two');
  await h.stop();
});

test('without a file the list still offers a debugger and a new configuration', async t => {
  const { h, action, until, file } = await setup(t);
  action('launch');
  assert.equal((await until('launch')).launch, undefined);
  action('start', { browses: true });
  const picker = await h.next('pick');
  assert.deepEqual(rows(picker), [['contributed', 'Threaded…'], ['configure', 'Add Configuration…']]);
  assert.equal(picker.items[1].alwaysShow, true);
  h.result(picker, undefined, false);
  assert.throws(() => readFileSync(file), /ENOENT/);
  await h.stop();
});

test('Add Configuration makes room in the list and asks for suggestions', async t => {
  const files = [
    ['{\n  "configurations": [{ "name": "One" }]\n}\n', '{\n  "configurations": [\n    |\n    { "name": "One" }]\n}\n'],
    ['{\n  "configurations": []\n}', '{\n  "configurations": [\n    |\n  ]\n}'],
    ['{\n  "configurations": [\n    {}\n  ]\n}', '{\n  "configurations": [\n    |\n    {}\n  ]\n}'],
    // The lists of compounds have the same name.
    ['{ "compounds": [{ "configurations": ["a"] }],\n"configurations": [ {}] }',
      '{ "compounds": [{ "configurations": ["a"] }],\n"configurations": [\n  |\n  {}] }'],
    ['{\r\n  // Note\r\n  "version": "0.2.0"\r\n}', '{\r\n  // Note\r\n  "version": "0.2.0",\r\n  "configurations": [\r\n    |\r\n  ]\r\n}'],
  ];
  const { h, file } = await setup(t, files[0][0], { settings: { 'editor.tabSize': 2 } });
  for (const [i, [text, expected]] of files.entries()) {
    const show = () => h.send({ type: 'document', path: file, version: i + 1, active: true, text, languageId: 'jsonc' });
    if (i) show();
    h.command('debug.addConfiguration');
    if (!i) {
      const open = await h.next('open');
      assert.equal(open.path, file);
      show();
      h.result(open);
    }
    const edit = await h.next('edit');
    const [{ line, character }] = edit.selection.after;
    const lines = edit.text.split('\n');
    lines[line] = lines[line].slice(0, character) + '|' + lines[line].slice(character);
    assert.equal(lines.join('\n'), expected);
    h.result(edit);
    assert.equal((await h.next('triggerSuggest')).automatic, false);
  }
  await h.stop();
});

test('Add Config puts a shared configuration into the file of the workspace', async t => {
  const p = project(t);
  const file = join(p.dir, 'Team.code-workspace');
  const roots = [{ path: p.root, name: 'App' }];
  const text = '{\n    "folders": [],\n    "launch": { "compounds": [] }\n}';
  writeFileSync(file, text);
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(roots), CODE_GPUI_WORKSPACE_FILE: file };
  const h = await launch(t, p, resolve('test/thread-debug'));
  h.send({ type: 'debug', action: 'chooseLaunch' });
  const picker = await h.next('pick');
  assert.deepEqual(rows(picker).slice(1), [['configure', 'Add Config (App)…'], ['configure', 'Add Config (Workspace)…']]);
  h.result(picker, 2);
  const open = await h.next('open');
  h.send({ type: 'document', path: open.path, version: 1, active: true, text, languageId: 'jsonc' });
  h.result(open);
  const edit = await h.next('edit');
  assert.ok(edit.text.includes('"compounds": []') && edit.text.includes('"configurations": ['), edit.text);
  h.result(edit);
  await h.next('triggerSuggest');
  await h.stop();
});

test('scripts of all programs are listed only while someone looks', async t => {
  const { h, p, action, until } = await setup(t, {
    configurations: ['Front', 'Back'].map(name => ({ name, type: 'inline', request: 'launch', loadedSources: true, program: join(resolve('.'), 'x.js') })),
    compounds: [{ name: 'Pair', configurations: ['Front', 'Back'] }],
  }, { fixture: 'inline-debug' });
  action('start', { browses: true });
  h.result(await h.next('pick'), 2);
  const { sessions } = await until('sessions', u => u.sessions.length === 2 && u.sessions.every(s => s.status === 'running'));
  const emit = (command, args) => h.send({ type: 'command', id: 'inline.loaded', args: [command, args] });
  h.command('inline.listRequests');
  assert.equal((await h.message()).count, 0);
  action('scripts', { value: true });
  const names = update => Object.fromEntries(update.sessions.map(({ name, rows }) => [name, rows.map(({ parts }) => parts.at(-1)).sort()]));
  const all = ['missing.js', 'runtime.js', 'slow.js', 'x.js', 'x.js'];
  const list = await until('scripts', u => u.sessions.length === 2 && u.sessions.every(s => s.rows.length));
  assert.deepEqual(names(list), { Front: all, Back: all });
  const own = list.sessions.find(session => session.id === sessions[0].id);
  const runtime = own.rows.find(row => row.parts.at(-1) === 'runtime.js');
  // One is the file, the other is what the debugger made of it.
  assert.deepEqual(own.rows.filter(row => row.parts.at(-1) === 'x.js').map(row => row.path.includes('Reference 42')).sort(), [false, true]);
  // A program in the background shows its script too.
  action('openScript', { session: own.id, id: runtime.id, pinned: true });
  const doc = await h.next('virtualDocument');
  assert.equal(doc.debugSession, own.id);
  h.result(doc);
  emit('emitLoaded', { reason: 'new', source: { path: join(p.root, 'src', 'new.js') } });
  const more = await until('scripts', u => u.sessions.some(s => s.rows.length === 6));
  const added = more.sessions.find(s => s.rows.length === 6).rows.at(-1);
  assert.deepEqual(added.parts, ['src', 'new.js']);
  action('scripts', { value: false });
  action('stopAll');
  await until('state', u => u.status === 'idle');
  await h.stop();
});

test('values that the debugger invalidates are read again at the same place', async t => {
  const { h, p, action, until, isRunning } = await setup(t, { configurations: [config('One', { cursor: join(resolve('.'), 'x.demo'), nested: true })] });
  action('start');
  await isRunning();
  const emit = (event, body) => h.send({ type: 'command', id: 'threaded.event', args: [event, body] });
  emit('stopped', { reason: 'breakpoint', threadId: 0 });
  const first = await until('stack');
  await until('variables', u => u.parent === 31);
  action('frame', { id: 1, context: first.context });
  const second = await until('stack', u => u.selected === 1);
  await until('variables', u => u.parent === 31);
  emit('invalidated', { areas: ['variables'] });
  const third = await until('stack', u => u.context !== second.context);
  assert.deepEqual([third.selected, third.quiet], [1, true]);
  await until('variables', u => u.parent === 31);
  emit('invalidated', {});
  const last = await until('stack', u => u.context !== third.context);
  assert.deepEqual([last.selected, last.quiet], [1, true]);
  assert.ok(p.root);
  await h.stop();
});

const paths = parts => parts.map(part => part.replaceAll('/', process.platform === 'win32' ? '\\' : '/'));
const base = process.platform === 'win32' ? 'c:' : '';
const folder = (name, path) => ({ name, uri: { fsPath: paths([base + path])[0] } });
const here = { platform: process.platform, paths: nodePath, path: uri => uri.fsPath };

test('a script has the folders that a person knows', () => {
  const app = folder('App', '/work/app'), lib = folder('Lib', '/work/app/lib');
  const at = (path, folders = [app], home = folder('', '/home/me').uri.fsPath) => placeOf(path.startsWith('/') ? paths([base + path])[0] : path, folders, here, home);
  assert.deepEqual(at('/work/app/src/a.js'), { parts: ['src', 'a.js'], rank: 999 });
  assert.deepEqual(at('/work/app/src/a.js', [app, lib]), { parts: ['App', 'src', 'a.js'], rank: 0 });
  assert.deepEqual(at('/work/app/lib/a.js', [app, lib]), { parts: ['Lib', 'a.js'], rank: 1 });
  assert.deepEqual(at('/work/app2/a.js').parts.slice(-3), ['work', 'app2', 'a.js']);
  assert.deepEqual(at('https://host:80/a%20b/c.js'), { parts: ['https://host:80', 'a b', 'c.js'], rank: 999 });
  assert.deepEqual(at('https://host/%zz.js').parts, ['https://host', '%zz.js']);
  assert.deepEqual(at('<node_internals>/net.js'), { parts: ['<node_internals>', 'net.js'], rank: 1000 });
  assert.deepEqual(at('eval.js'), { parts: ['eval.js'], rank: 999 });
  if (process.platform === 'win32') assert.equal(at('/other/a.js').parts[0], 'C:');
  else assert.deepEqual(at('/home/me/a.js').parts, ['~', 'a.js']);
  // Another computer has paths of its own, and nobody knows the home there.
  const far = { far: true, platform: 'win32', paths: win32, path: uri => uri.there };
  const there = path => placeOf(path, [{ name: 'App', uri: { there: 'd:\\work' } }], far);
  assert.deepEqual(there('d:\\work\\src\\a.js'), { parts: ['src', 'a.js'], rank: 999 });
  assert.deepEqual(there('c:\\lib\\a.js').parts, ['C:', 'lib', 'a.js']);
});

test('the list for a new file leaves out debuggers that hide or are off', async t => {
  const { h, action } = await setup(t, undefined, { fixture: 'chosen-debuggers-fixture' });
  action('configure');
  const picker = await h.next('pick');
  assert.deepEqual(picker.items.map(item => item.label), ['Other', 'Shown']);
  h.send({ type: 'result', id: picker.requestId, ok: false });
  await h.stop();
});

test('a hidden debugger runs, and one that is off says so', async t => {
  const own = type => ({ name: type, type, request: 'launch' });
  const { h, folder, action, isRunning, until } = await setup(t, { configurations: [own('hidden'), own('disabled')] }, { fixture: 'chosen-debuggers-fixture' });
  action('start', { wanted: { name: 'disabled', folder } });
  assert.match((await h.next('error')).text, /'disabled' is installed but not supported in this environment/);
  action('start', { wanted: { name: 'hidden', folder } });
  const { sessions: [session] } = await until('sessions', update => update.sessions.length);
  assert.equal(session.name, 'hidden');
  await isRunning();
  await h.stop("Error: Configured debug type 'disabled' is installed but not supported in this environment.");
});
