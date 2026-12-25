// Extensions that run on another computer, next to VS Code's own server.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import fixture from './remote-fixture/server.cjs';

const server = await buildServer();
const { URI, connect, startThere } = await import(pathToFileURL(join(server, 'out/client.js')).href);
const { version } = JSON.parse(readFileSync(join(server, 'package.json')));
const authority = 'test+box', FIRST = 5e8;

const code = `const vscode = require('vscode');
exports.activate = context => {
  const run = (id, call) => context.subscriptions.push(vscode.commands.registerCommand('there.' + id, call));
  run('where', () => ({ side: process.env.CODE_GPUI_SIDE, remote: vscode.env.remoteName, kind: context.extension.extensionKind,
    folder: vscode.workspace.workspaceFolders[0].uri.toString(), own: context.extensionUri.scheme }));
  run('state', state => state.resourceUri.toString());
  const item = vscode.window.createStatusBarItem();
  item.text = 'Over there';
  item.show();
  const git = vscode.scm.createSourceControl('box', 'Box', vscode.workspace.workspaceFolders[0].uri);
  git.createResourceGroup('all', 'All').resourceStates = [{ resourceUri: vscode.Uri.joinPath(git.rootUri, 'a.txt') }];
  vscode.languages.registerHoverProvider('plaintext', { provideHover: (doc, at) => new vscode.Hover(doc.lineAt(at).text + ' from there') });
};`;

test('an extension runs over there and talks with the workbench here', async t => {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const there = await fixture.startServer({ server, dir });
  const ends = [() => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 }), there.stop];
  t.after(async () => { for (const end of ends.reverse()) await end(); });
  const link = await connect(() => there, { authority });
  ends.push(link.end);
  const own = join(there.home, 'own');
  mkdirSync(own);
  writeFileSync(join(own, 'main.js'), code);
  const id = { value: 'test.there', _lower: 'test.there' };
  const extension = { identifier: id, publisher: 'test', name: 'there', version: '1.0.0', engines: { vscode: '*' }, main: './main.js',
    activationEvents: ['*'], extensionLocation: link.uri(own), isBuiltin: false, isUserBuiltin: false, isUnderDevelopment: false, targetPlatform: 'undefined' };
  const folder = { uri: link.uri(there.files), name: 'files', index: 0 };
  const calls = [], waiting = [];
  const init = { quality: 'stable', environment: { appName: 'Code GPUI', appHost: 'desktop', appLanguage: 'en', appUriScheme: 'code-gpui', extensionLogLevel: [] },
    workspace: { id: 'box', name: 'files', configuration: null, folders: [folder] }, telemetryInfo: { sessionId: '', machineId: '', sqmId: '', devDeviceId: '', firstSessionDate: '' },
    extensions: { versionId: 1, allExtensions: [extension], activationEvents: { [id.value]: ['*'] }, myExtensions: [id] },
    consoleForward: { includeStack: false, logNative: false }, logLevel: 3, loggers: [], autoStart: true, uiKind: 1 };
  const { commit } = JSON.parse(readFileSync(join(server, 'product.json')));
  const host = await startThere(() => there, { commit, version, environment: link.environment }, { number: 5, authority, init, serve(service, method, args) {
    calls.push([service, method, args]);
    for (const look of waiting) look();
  } });
  ends.push(host.end);
  const call = (service, method) => new Promise(resolve => {
    const look = () => {
      const found = calls.find(call => call[0] === service && call[1] === method);
      if (found) resolve(found[2]);
    };
    waiting.push(look);
    look();
  });
  // What the workbench says too early waits.
  const configuration = { contents: {}, overrides: [], keys: [], raw: undefined };
  const layers = ['defaults', 'policy', 'application', 'userLocal', 'userRemote', 'workspace'];
  host.ext('ExtHostConfiguration').$initializeConfiguration({ ...Object.fromEntries(layers.map(name => [name, configuration])), folders: [], configurationScopes: [] });
  host.ext('ExtHostWorkspace').$initializeWorkspace(init.workspace, 1, true);
  await host.connected;

  const commands = host.ext('ExtHostCommands');
  await call('MainThreadLanguageFeatures', '$registerHoverProvider');
  assert.deepEqual(await commands.$executeContributedCommand('there.where'),
    { side: 'there', remote: 'test', kind: 2, folder: URI.file(there.files).toString(), own: 'file' });

  const [handle, , , , root] = await call('MainThreadSCM', '$registerSourceControl');
  assert.equal(handle, FIRST);
  // Addresses change on the way, so nobody here takes them for files of this computer.
  assert.equal(URI.revive(root).toString(), folder.uri.toString());
  const [, , splices] = await call('MainThreadSCM', '$registerGroups');
  const [[group, [[, , [[state]]]]]] = splices;
  assert.equal(await commands.$executeContributedCommand('there.state', { $mid: 3, sourceControlHandle: handle, groupHandle: group, handle: state }),
    URI.file(join(there.files, 'a.txt')).toString());
  assert.match((await call('MainThreadStatusBar', '$setEntry'))[0], /^50000000\d$/);

  const [hover] = await call('MainThreadLanguageFeatures', '$registerHoverProvider');
  assert.ok(hover >= FIRST && hover < FIRST + 100, String(hover));
  const file = link.uri(join(there.files, 'side.txt'));
  await host.ext('ExtHostDocumentsAndEditors').$acceptDocumentsAndEditorsDelta({ addedDocuments: [
    { uri: file, versionId: 1, lines: ['A word'], EOL: '\n', languageId: 'plaintext', isDirty: false, encoding: 'utf8' }] });
  const { contents } = await host.ext('ExtHostLanguageFeatures').$provideHover(hover, file, { lineNumber: 1, column: 1 }, undefined);
  assert.equal(contents[0].value, 'A word from there');

  // The server ends, and with it everything that runs there.
  await there.stop();
  host.stop();
  await host.gone;
  assert.equal(host.alive(), false);
});
