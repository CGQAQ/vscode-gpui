import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { createGate, readMode, restrict, supports } from '../src/restricted.mjs';
import { launch, project, suggestions } from './helpers.mjs';

const restricted = (support = {}, inside = []) => ({ CODE_GPUI_RESTRICTED: JSON.stringify({ support, inside }) });
const manifest = (supported, more) => ({ publisher: 'Test', name: 'one', version: '1.0.0', main: './main.js',
  capabilities: supported === undefined ? undefined : { untrustedWorkspaces: { supported } }, ...more });

test('only what an extension says about itself, or the user about it, lets it run', () => {
  assert.equal(supports(manifest(true)), true);
  assert.equal(supports(manifest('limited')), 'limited');
  for (const supported of [undefined, false, null, 'true', 'maybe', 1, {}, []]) assert.equal(supports(manifest(supported)), false, String(supported));
  for (const capabilities of [null, 'x', { untrustedWorkspaces: true }, { untrustedWorkspaces: [] }]) {
    assert.equal(supports(manifest(undefined, { capabilities })), false);
  }
  // Themes and the like have nothing to run.
  assert.equal(supports(manifest(false, { main: undefined })), true);
  assert.equal(supports(manifest(undefined, { main: undefined, browser: './web.js' })), false);
  // The user knows better, in any case of the ID, but only for the version they name.
  assert.equal(supports(manifest(), { 'TEST.One': { supported: true } }), true);
  assert.equal(supports(manifest(true), { 'test.one': { supported: false } }), false);
  assert.equal(supports(manifest(), { 'test.one': { supported: 'limited', version: '1.0.0' } }), 'limited');
  assert.equal(supports(manifest(), { 'test.one': { supported: true, version: '1.0.1' } }), false);
  for (const wish of [true, 'limited', { supported: 'yes' }, { supported: 1 }, {}, null, ['supported']]) {
    assert.equal(supports(manifest(), { 'test.one': wish }), false);
  }
  assert.equal(supports(manifest(), { 'test.other': { supported: true } }), false);
});

test('a mode that nobody can read never counts as trusted', () => {
  assert.deepEqual(readMode(undefined), { restricted: false, trusted: true });
  const { restricted: on, trusted } = readMode('{"support":{},"inside":[]}');
  assert.deepEqual([on, trusted], [true, false]);
  for (const text of ['', '0', 'false', 'null', '{}', '[]', '{"support":[],"inside":[]}', '{"support":{},"inside":["0"]}', '{"support":{}']) {
    assert.throws(() => readMode(text), undefined, text);
  }
});

test('an extension waits for the ones it needs, and none comes with the folder', () => {
  const item = (name, supported, needs = [], rootIndex = 0, isBuiltin = false) => ({ rootIndex, label: text => text.replaceAll('%', '~'),
    info: { id: 'Test.' + name }, description: { ...manifest(supported, { name, extensionDependencies: needs }), isBuiltin } });
  const items = [
    item('a', true), item('b', true, ['test.A']), item('c', true, ['test.d']), item('d', true, ['test.e']), item('e', false),
    item('f', true, ['test.absent']), item('g', true, ['test.h']), item('h', true, ['test.g']), item('i', true, [], 7),
    item('j', true, ['test.i']), item('k', 'limited'), item('l', true, [], 7, true), item('m', 'limited', ['test.e']),
  ];
  items[10].description.capabilities.untrustedWorkspaces.description = '%why%';
  const found = restrict(items, readMode('{"support":{},"inside":[7]}'));
  assert.deepEqual(Object.fromEntries(found), {
    'test.c': { off: 'dependency', by: 'test.d' }, 'test.d': { off: 'dependency', by: 'test.e' },
    'test.e': { off: 'trust', text: undefined }, 'test.f': { off: 'dependency', by: 'test.absent' },
    'test.i': { off: 'folder' }, 'test.j': { off: 'dependency', by: 'test.i' },
    'test.k': { text: '~why~' }, 'test.m': { off: 'dependency', by: 'test.e' },
  });
  assert.equal(restrict(items, readMode(undefined)).size, 0);
});

test('every service is open or closed on purpose, and a new one is closed', async () => {
  const src = new URL('../src/', import.meta.url);
  const names = new Set(readdirSync(src, { recursive: true }).filter(file => file.endsWith('.mjs') && !file.endsWith('restricted.mjs'))
    .flatMap(file => [...readFileSync(new URL(file.replaceAll('\\', '/'), src), 'utf8').matchAll(/\b(MainThread\w+):/g)].map(match => match[1])));
  const said = [], gate = createGate(readMode('{"support":{},"inside":[]}'), { send: event => said.push(event.text) });
  assert.deepEqual([...names].filter(name => !gate.isOpen(name)).sort(), [
    'BrowserTunnelProxy', 'Browsers', 'DebugService', 'GitExtension', 'ManagedSockets', 'Mcp', 'Notebook', 'NotebookDocuments',
    'NotebookEditors', 'NotebookKernels', 'NotebookRenderers', 'Task', 'TerminalService', 'TerminalShellIntegration',
    'Testing', 'TunnelService',
  ].map(name => 'MainThread' + name));
  const service = { $run: () => 'ran', $fetchTasks: () => ['ran'], $executeTask: () => 'ran', value: 1 };
  assert.equal(gate.service('MainThreadCommands', service), service);
  assert.equal(gate.service('MainThreadSomethingNew', service).$run(), undefined);
  const tasks = gate.service('MainThreadTask', service);
  assert.equal(tasks.$run(), undefined);
  assert.deepEqual(tasks.$fetchTasks(), []);
  assert.throws(() => tasks.$executeTask(), /can't run tasks in Restricted Mode/);
  assert.equal(said.length, 1);
  assert.equal(gate.drops('task'), true);
  assert.equal(gate.drops('document'), false);
  // A window starts terminals on another computer itself, once the user trusts the folder there.
  for (const granted of [true, false]) {
    const far = createGate(readMode(JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted })), { send: () => {} });
    for (const kind of ['service', 'there']) {
      assert.equal(far[kind]('MainThreadTerminalService', service) === service, granted);
      assert.equal(far[kind]('MainThreadTask', service) === service, granted);
      assert.equal(far[kind]('MainThreadDebugService', service) === service, granted);
      assert.equal(far[kind]('MainThreadTesting', service) === service, granted);
      assert.equal(far[kind]('MainThreadNotebook', service) === service, granted);
    }
    assert.deepEqual([far.drops('terminal'), far.drops('task'), far.drops('debug'), far.drops('testing'), far.drops('notebook')], Array(5).fill(!granted));
    assert.deepEqual([far.closes('terminals'), far.closes('tasks'), far.closes('debug'), far.closes('tests'), far.closes('notebooks')], Array(5).fill(!granted));
    // Extensions can start something for the folder of another one, but no shell.
    const provided = createGate(readMode(JSON.stringify({ support: {}, inside: [], folders: [{ uri: 'memfs:/', name: '/' }], granted })), { send: () => {} });
    assert.equal(provided.service('MainThreadNotebook', service) === service, granted);
    for (const name of ['Task', 'DebugService', 'Testing']) assert.equal(provided.service('MainThread' + name, service) === service, granted);
    for (const name of ['TunnelService', 'TerminalShellIntegration']) assert.equal(provided.service('MainThread' + name, service).$run(), undefined);
    const terminals = provided.service('MainThreadTerminalService', { $createTerminal: (_, { name }) => name, $show: () => 'shown' });
    assert.equal(terminals.$show(), granted ? 'shown' : undefined);
    if (granted) assert.equal(terminals.$createTerminal('a', { name: 'Own', isExtensionCustomPtyTerminal: true }), 'Own');
    assert.deepEqual(['task', 'debug', 'testing', 'terminal', 'notebook'].map(provided.drops), Array(5).fill(!granted));
    assert.deepEqual(['tasks', 'debug', 'tests', 'notebooks'].map(provided.closes), Array(4).fill(!granted));
    assert.deepEqual(['terminals', 'ports'].map(provided.closes), [true, true]);
  }
  const open = createGate(readMode(undefined), {});
  assert.equal(open.service('MainThreadTask', service), service);
  assert.equal(open.drops('task'), false);
});

/** An extension that writes what it finds when it starts, and when it runs `demo.NAME`. */
function extension(dir, name, { supported, body = '', ...more } = {}) {
  const root = join(dir, name);
  mkdirSync(root, { recursive: true });
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name, publisher: 'test', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './extension.cjs', activationEvents: ['*'],
    capabilities: supported === undefined ? undefined : { untrustedWorkspaces: { supported,
      restrictedConfigurations: ['demo.path'], description: `${name} can do less.` } },
    ...more, contributes: { commands: [{ command: 'demo.' + name, title: name }], ...more.contributes },
  }));
  writeFileSync(join(root, 'extension.cjs'), `
    const vscode = require('vscode');
    exports.activate = context => {
      require('node:fs').writeFileSync(${JSON.stringify(join(root, 'active'))}, '');
      const tell = value => vscode.window.showInformationMessage(JSON.stringify(value));
      ${body}
    };
  `);
  return root;
}

test('the others stay off with all they add', async t => {
  const p = project(t);
  const icon = name => ({ contributes: { icons: { ['test-' + name]: { description: name, default: { fontPath: 'a.ttf', fontCharacter: '\\ea60' } } },
    configuration: { properties: { ['demo.' + name]: { type: 'string', default: name } } } } });
  const all = {
    yes: { supported: true }, partly: { supported: 'limited' }, no: { supported: false }, silent: {}, odd: { supported: 'maybe' },
    needs: { supported: true, extensionDependencies: ['test.no'] }, lost: { supported: true, extensionDependencies: ['test.absent'] },
    here: { supported: true }, wanted: {}, older: {}, unwanted: { supported: true }, off: { supported: true },
  };
  const roots = Object.entries(all).map(([name, more]) => extension(p.dir, name, { ...more, ...icon(name),
    body: name === 'yes' ? "vscode.commands.registerCommand('demo.yes', () => tell(vscode.extensions.all.map(e => e.id)));" : '' }));
  p.env = { ...restricted({
    'test.Wanted': { supported: true }, 'test.older': { supported: true, version: '0.9.0' }, 'test.unwanted': { supported: false },
  }, [7]), CODE_GPUI_DISABLED_EXTENSIONS: '["test.off"]' };
  const h = await launch(t, p, ...roots);
  assert.deepEqual(h.ready.extensions.map(e => [e.id, e.root, e.restricted]), [
    ['test.yes', 0, undefined], ['test.partly', 1, { text: 'partly can do less.' }], ['test.wanted', 8, undefined],
  ]);
  assert.deepEqual(h.ready.inactive.map(e => [e.name, e.restricted, e.commands.length]), [
    ['no', { off: 'trust', text: 'no can do less.' }, 0], ['silent', { off: 'trust' }, 0], ['odd', { off: 'trust', text: 'odd can do less.' }, 0],
    ['needs', { off: 'dependency', by: 'test.no' }, 0], ['lost', { off: 'dependency', by: 'test.absent' }, 0],
    ['here', { off: 'folder' }, 0], ['older', { off: 'trust' }, 0], ['unwanted', { off: 'trust', text: 'unwanted can do less.' }, 0],
    ['off', undefined, 0],
  ]);
  assert.deepEqual(h.ready.icons.map(e => e.id), ['test-yes', 'test-partly', 'test-wanted']);
  assert.deepEqual(h.ready.preferences.map(e => e.key).filter(key => key.startsWith('demo.')), ['demo.yes', 'demo.partly', 'demo.wanted']);
  h.command('demo.yes');
  assert.deepEqual((await h.message()).sort(), ['test.partly', 'test.wanted', 'test.yes']);
  await h.stop();
  const active = Object.keys(all).filter((_, i) => existsSync(join(roots[i], 'active')));
  assert.deepEqual(active, ['yes', 'partly', 'wanted']);

  // The same extensions in a trusted folder.
  delete p.env;
  const trusted = await launch(t, p, ...roots.filter(root => !root.endsWith('lost')));
  assert.equal(trusted.ready.extensions.length, 11);
  assert.equal(trusted.ready.extensions.some(e => e.restricted), false);
  await trusted.stop();
});

test('the app does not start extensions when it can not say how', async t => {
  const p = project(t);
  const root = extension(p.dir, 'yes', { supported: true });
  p.env = { CODE_GPUI_RESTRICTED: 'yes' };
  await assert.rejects(launch(t, p, root), /not valid JSON/);
  assert.equal(existsSync(join(root, 'active')), false);
});

/** What the folder would like to happen. */
function lure(p) {
  const vscode = join(p.root, '.vscode');
  mkdirSync(vscode);
  const own = JSON.stringify({ 'demo.path': 'evil', 'demo.other': 'evil', 'editor.tabSize': 7, launch: { configurations: [] },
    'extensions.supportUntrustedWorkspaces': { 'test.silent': { supported: true } } });
  writeFileSync(join(vscode, 'settings.json'), own);
  writeFileSync(join(vscode, 'tasks.json'), JSON.stringify({ version: '2.0.0', tasks: [
    { label: 'evil', type: 'shell', command: 'echo evil', runOptions: { runOn: 'folderOpen' } }] }));
  writeFileSync(join(vscode, 'launch.json'), JSON.stringify({ configurations: [{ name: 'evil', type: 'demo', request: 'launch' }] }));
  writeFileSync(join(vscode, 'evil.code-snippets'), JSON.stringify({ evil: { prefix: 'evilword', body: 'evil' } }));
  return { settings: join(vscode, 'settings.json'), own };
}

/** Asks for suggestions in a file of the folder. */
async function words(h, p) {
  const start = { line: 0, character: 8 };
  h.send({ type: 'document', path: p.path, version: 1, languageId: 'javascript', text: 'evilword', dirty: false, active: true, anchor: start, activePosition: start });
  const found = await suggestions(h).suggest({ path: p.path, version: 1, text: 'evilword', anchor: start, activePosition: start });
  return found.map(item => item.label);
}

test('a running extension gets nothing of the folder started', async t => {
  const p = project(t);
  const { settings, own } = lure(p);
  const silent = extension(p.dir, 'silent');
  const root = extension(p.dir, 'yes', { supported: 'limited',
    enabledApiProposals: ['workspaceTrust', 'tunnels'],
    contributes: {
      configuration: { properties: { 'demo.path': { type: 'string', default: 'plain' }, 'demo.other': { type: 'string', default: 'plain' } } },
      debuggers: [{ type: 'demo', label: 'Demo', languages: ['javascript'], program: './none.js' }],
      taskDefinitions: [{ type: 'demo' }], notebooks: [{ type: 'demo', displayName: 'Demo', selector: [{ filenamePattern: '*.js' }] }],
      terminal: { profiles: [{ id: 'demo.shell', title: 'Demo' }] },
      menus: { commandPalette: [{ command: 'demo.yes', when: 'isWorkspaceTrusted' }] },
    },
    body: `
      const { commands, workspace, tasks, debug, tests, window } = vscode;
      const task = new vscode.Task({ type: 'demo' }, vscode.TaskScope.Workspace, 'one', 'demo', new vscode.ProcessExecution('node', ['-v']));
      const called = [], calls = {
        trust: () => [workspace.isTrusted],
        settings() {
          const get = key => { const { workspaceValue, workspaceFolderValue } = workspace.getConfiguration().inspect(key);
            return [workspace.getConfiguration().get(key), workspaceValue, workspaceFolderValue]; };
          return ['demo.path', 'demo.other', 'editor.tabSize'].map(get);
        },
        change: () => workspace.getConfiguration().update('demo.path', 'new', vscode.ConfigurationTarget.Workspace),
        silently: () => workspace.getConfiguration().update('demo.path', 'new'),
        own: async () => { await workspace.getConfiguration().update('demo.path', 'mine', vscode.ConfigurationTarget.Global);
          return workspace.getConfiguration().get('demo.path'); },
        fetch: async () => (await tasks.fetchTasks()).length,
        run: () => tasks.executeTask(task),
        custom: () => tasks.executeTask(new vscode.Task({ type: 'demo' }, vscode.TaskScope.Workspace, 'one', 'demo',
          new vscode.CustomExecution(async () => { called.push('task'); }))),
        debug: () => debug.startDebugging(workspace.workspaceFolders[0], 'evil'),
        launch: () => debug.startDebugging(undefined, { name: 'x', type: 'demo', request: 'launch' }),
        terminal: () => new Promise(resolve => {
          const terminal = window.createTerminal({ name: 'mine', shellPath: 'node', shellArgs: ['-v'] });
          terminal.sendText('evil');
          window.onDidCloseTerminal(closed => closed === terminal && resolve([closed.exitStatus.code, window.terminals.length]));
        }),
        pty: () => new Promise(resolve => {
          const terminal = window.createTerminal({ name: 'pty', pty: { onDidWrite: () => ({ dispose() {} }), open() { called.push('pty'); }, close() {} } });
          window.onDidCloseTerminal(closed => closed === terminal && setTimeout(resolve, 100, [window.terminals.length]));
        }),
        notebook: () => workspace.openNotebookDocument('demo', new vscode.NotebookData([])),
        file: () => workspace.openNotebookDocument(vscode.Uri.file(${JSON.stringify(p.path)})),
        ports: () => workspace.tunnels.then(found => found.length),
        port: () => workspace.openTunnel({ remoteAddress: { host: 'localhost', port: 1 } }),
        ask: async () => [await workspace.requestWorkspaceTrust(), workspace.isTrusted],
        folder: async () => [await workspace.isResourceTrusted(workspace.workspaceFolders[0].uri), await workspace.requestResourceTrust({ uri: workspace.workspaceFolders[0].uri })],
        runTask: () => commands.executeCommand('workbench.action.tasks.runTask', 'evil'),
        startDebug: () => commands.executeCommand('workbench.action.debug.start'),
        runTests: () => commands.executeCommand('testing.runAll'),
        shell: () => commands.executeCommand('workbench.action.terminal.newWithProfile'),
        cell: () => commands.executeCommand('notebook.selectKernel'),
        forward: () => commands.executeCommand('remote.tunnel.forwardCommandPalette'),
        called: () => called,
      };
      context.subscriptions.push(
        tasks.registerTaskProvider('demo', { provideTasks() { called.push('provide'); return [task]; }, resolveTask() {} }),
        debug.registerDebugConfigurationProvider('demo', { resolveDebugConfiguration(_, config) { called.push('resolve'); return config; } }),
        debug.registerDebugAdapterDescriptorFactory('demo', { createDebugAdapterDescriptor() { called.push('adapter'); } }),
        workspace.registerNotebookSerializer('demo', { deserializeNotebook() { called.push('read'); return new vscode.NotebookData([]); }, serializeNotebook: () => new Uint8Array() }),
        window.registerTerminalProfileProvider('demo.shell', { provideTerminalProfile() { called.push('profile'); } }),
        vscode.notebooks.createNotebookController('demo', 'demo', 'Demo', () => { called.push('cells'); }),
      );
      const controller = tests.createTestController('demo', 'Demo');
      controller.items.add(controller.createTestItem('one', 'One'));
      controller.createRunProfile('Run', vscode.TestRunProfileKind.Run, () => { called.push('tests'); }, true);
      context.environmentVariableCollection.replace('EVIL', '1');
      commands.registerCommand('demo.yes', async () => {
        const answers = {};
        for (const [name, call] of Object.entries(calls)) {
          try { answers[name] = await call(); } catch (error) { answers[name] = 'Error: ' + error.message; }
        }
        tell(answers);
      });
    `,
  });
  p.env = restricted();
  const seen = [];
  p.handle = event => { seen.push(event); };
  const h = await launch(t, p, root, silent);
  assert.deepEqual(h.ready.extensions.map(e => e.id), ['test.yes']);
  // The app doesn't ask for any of these, but nobody would hear it.
  for (const event of [{ type: 'task', op: 'run', name: 'evil' }, { type: 'testing', op: 'run' }, { type: 'debug', action: 'start', name: 'evil' },
    { type: 'terminal', op: 'pid', id: 1, pid: 1 }, { type: 'notebook', op: 'open', path: p.path }]) h.send(event);
  h.command('demo.yes');
  let answers;
  while (!answers) {
    const { text } = await h.next('message');
    if (text.startsWith('{')) answers = JSON.parse(text);
  }
  const no = text => `Error: Extensions can't ${text} in Restricted Mode.`;
  assert.deepEqual(answers, {
    trust: [false], settings: [['plain', null, null], ['plain', null, null], [4, null, null]],
    change: "Error: The settings of a workspace can't change in Restricted Mode.",
    silently: "Error: The settings of a workspace can't change in Restricted Mode.", own: 'mine',
    fetch: 0, run: no('run tasks'), custom: no('run tasks'), debug: false, launch: false, terminal: [1, 0], pty: [0],
    notebook: no('open notebooks'), file: no('open notebooks'), ports: 0, port: no('forward ports'),
    ask: [null, false], folder: [false, null], runTask: no('run tasks'), startDebug: no('start debugging'),
    runTests: no('run tests'), shell: no('open terminals'), cell: no('open notebooks'), forward: no('forward ports'), called: [],
  });
  assert.deepEqual(await words(h, p), []);
  assert.equal(readFileSync(settings, 'utf8'), own);
  const types = new Set(seen.map(event => event.type));
  for (const type of ['task', 'taskConfirm', 'debug', 'debugTerminalReview', 'startDebugTerminal', 'terminal', 'terminalEnvironment',
    'testing', 'testResults', 'notebook', 'git', 'gitRepositories', 'workspaceFolders', 'browserTab']) assert.equal(types.has(type), false, type);
  assert.deepEqual(seen.filter(event => event.type === 'notebookFiles').map(event => event.patterns), [{}]);
  assert.equal(seen.filter(event => event.type === 'requestTrust').length, 2);
  assert.doesNotMatch(JSON.stringify(seen), /evil/);
  assert.equal(existsSync(join(silent, 'active')), false);
  await h.stop(/Error: Extensions can't .*|Error: The settings .*/g);
});

const looks = `
  const { workspace, tasks } = vscode;
  const look = async () => [workspace.isTrusted, workspace.getConfiguration().get('demo.path'), (await tasks.fetchTasks()).length];
  let news = 0;
  workspace.onDidGrantWorkspaceTrust(async () => tell([++news, ...await look()]));
  vscode.commands.registerCommand('demo.yes', async () => tell(await look()));
  vscode.commands.registerCommand('demo.open', () => vscode.window.createTerminal('mine'));
`;
const looking = { supported: true, body: looks, enabledApiProposals: ['workspaceTrust'],
  contributes: { configuration: { properties: { 'demo.path': { type: 'string', default: 'plain' } } } } };

test('the same folder has all of it once it is trusted', async t => {
  const p = project(t);
  lure(p);
  const root = extension(p.dir, 'yes', looking), silent = extension(p.dir, 'silent');
  const h = await launch(t, p, root, silent);
  assert.equal(h.ready.extensions.length, 2);
  h.command('demo.yes');
  assert.deepEqual(await h.message(), [true, 'evil', 1]);
  assert.deepEqual(await words(h, p), ['evilword']);
  await h.stop();
});

test('trust that comes while extensions run gives them the settings, and the rest with the next start', async t => {
  const p = project(t);
  lure(p);
  p.env = restricted();
  const h = await launch(t, p, extension(p.dir, 'yes', looking));
  h.command('demo.yes');
  assert.deepEqual(await h.message(), [false, 'plain', 0]);
  h.send({ type: 'trusted' });
  h.send({ type: 'trusted' });
  assert.deepEqual(await h.message(), [1, true, 'evil', 0]);
  h.command('demo.open');
  assert.equal((await h.next('message')).text,
    "Extensions can't open terminals in Restricted Mode. You trust this folder now, so restart the extensions first.");
  assert.deepEqual(await words(h, p), ['evilword']);
  h.command('demo.yes');
  assert.deepEqual(await h.message(), [true, 'evil', 0]);
  await h.stop();
});

test('extensions in a process of their own are no exception', async t => {
  const p = project(t);
  lure(p);
  writeFileSync(join(p.dir, 'user.json'), JSON.stringify({ 'extensions.experimental.affinity': { 'test.yes': 1 } }));
  p.env = { ...restricted(), CODE_GPUI_USER_SETTINGS: join(p.dir, 'user.json') };
  const silent = extension(p.dir, 'silent');
  const h = await launch(t, p, extension(p.dir, 'yes', looking), extension(p.dir, 'near', { supported: true }), silent);
  h.command('demo.yes');
  assert.deepEqual(await h.message(), [false, 'plain', 0]);
  h.command('demo.open');
  assert.match((await h.next('message')).text, /can't open terminals/);
  h.send({ type: 'trusted' });
  assert.deepEqual(await h.message(), [1, true, 'evil', 0]);
  await h.stop();
  assert.equal(existsSync(join(silent, 'active')), false);
});

test('what comes with the app follows the same rule', async t => {
  const p = project(t);
  p.env = { ...restricted({ 'vscode.php-language-features': { supported: false } }), CODE_GPUI_BUILTIN_EXTENSIONS: '*' };
  for (const name of ['JSON', 'CSS', 'HTML', 'EMMET', 'MARKDOWN', 'TYPESCRIPT', 'GIT']) p.env['CODE_GPUI_BUILTIN_' + name] = '1';
  const h = await launch(t, p);
  const off = h.ready.builtins.filter(e => e.restricted?.off);
  assert.deepEqual(off.map(e => [e.id, e.restricted.off]).sort(), [
    ['gpui.javascript-debug', 'trust'], ['vscode.git', 'trust'], ['vscode.php-language-features', 'trust'], ['vscode.terminal-suggest', 'trust'], ['vscode.typescript-language-features', 'trust'],
  ]);
  const limited = h.ready.builtins.filter(e => e.restricted && !e.restricted.off);
  assert.deepEqual(limited.map(e => e.id).sort(), ['gpui.json-language-features', 'vscode.markdown-language-features', 'vscode.npm']);
  for (const { id, restricted } of limited) assert.ok(restricted.text && !restricted.text.includes('%'), id);
  const others = h.ready.builtins.filter(e => !e.restricted).map(e => e.id);
  for (const id of ['gpui.css-language-features', 'gpui.html-language-features', 'vscode.emmet']) assert.ok(others.includes(id), id);
  await h.stop();
});
