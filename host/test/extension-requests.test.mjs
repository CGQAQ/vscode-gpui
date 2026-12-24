import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fsPath, launch, project } from './helpers.mjs';

const manifest = { publisher: 'test', version: '1.0.0', engines: { vscode: '^1.110.0' }, main: 'main.cjs' };

function extension(p, name, source, extra) {
  const dir = join(p.dir, name);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ ...manifest, name, ...extra }));
  writeFileSync(join(dir, 'main.cjs'), source);
  return dir;
}

test('an extension asks the user for another extension', async t => {
  const p = project(t);
  const caller = extension(p, 'caller', `const v = require('vscode');
exports.activate = context => context.subscriptions.push(v.commands.registerCommand('caller.run', async (id, ...args) => {
  const file = args[0]?.file && v.Uri.file(args[0].file);
  const told = await v.commands.executeCommand(id, ...file ? [file] : args).then(() => 'done', error => error.message);
  v.window.showInformationMessage(told);
}));`, { contributes: { commands: [{ command: 'caller.run', title: 'Run' }] } });
  const h = await launch(t, p, caller);
  const told = async () => (await h.next('message')).text;
  const run = (...args) => h.send({ type: 'command', id: 'caller.run', args });
  const asked = async () => {
    const { type, requestId, ...rest } = await h.next('extensionRequest');
    return { rest, answer: (value, ok) => h.result({ requestId }, value, ok) };
  };
  const install = 'workbench.extensions.installExtension';
  const options = { installPreReleaseVersion: true, enable: true, justification: { reason: 'For links', action: 'Open' } };
  for (const [args, expected] of [
    [['a.b'], { id: 'a.b', previews: false, enable: false }],
    [['a.b@1.2.3-x', { enable: true }], { id: 'a.b', version: '1.2.3-x', previews: false, enable: true }],
    [['a.b@prerelease'], { id: 'a.b', previews: true, enable: false }],
    [['a.b', options], { id: 'a.b', previews: true, enable: true, reason: 'For links · Open' }],
    [[{ file: join(p.dir, 'b.vsix') }], { file: fsPath(join(p.dir, 'b.vsix')), enable: false }],
  ]) {
    run(install, ...args);
    const question = await asked();
    assert.deepEqual(question.rest, { op: 'install', ...expected });
    question.answer(null, false);
    assert.equal(await told(), 'Canceled');
  }
  run('workbench.extensions.uninstallExtension', 'a.b');
  const removal = await asked();
  assert.deepEqual(removal.rest, { op: 'uninstall', id: 'a.b' });
  removal.answer('It is not there', false);
  assert.equal(await told(), 'It is not there');
  run('extension.open', 'a.b', 'features', false, 'commands');
  const page = await asked();
  assert.deepEqual(page.rest, { op: 'open', id: 'a.b', tab: 'features', feature: 'commands' });
  page.answer(null, true);
  assert.equal(await told(), 'done');

  // Nothing to ask about.
  run('workbench.extensions.uninstallExtension');
  assert.equal(await told(), 'Extension id required.');
  run(install, { scheme: 'https', path: '/b.vsix', authority: 'example.org' });
  assert.match(await told(), /ID of an extension or the URI of a VSIX/);
  assert.ok(!h.pendingTypes().includes('extensionRequest'));
  await h.stop();
});

for (const shown of [false, true]) {
  test(`extensions ${shown ? 'see' : 'do not see'} the navigator of Node.js`, async t => {
    const p = project(t);
    mkdirSync(join(p.dir, 'state'));
    const settings = shown ? { 'extensions.supportNodeGlobalNavigator': true,
      'extensions.experimental.deferredStartupFinishedActivation': true } : {};
    writeFileSync(join(p.dir, 'state', 'settings.json'), JSON.stringify(settings));
    const show = `const v = require('vscode');
const show = () => v.window.showInformationMessage(JSON.stringify([typeof navigator, typeof globalThis.navigator]));`;
    // Extensions that run in a browser too have always had one.
    const node = extension(p, 'node', `${show}\nexports.activate = show;`, { activationEvents: ['onStartupFinished'] });
    const run = "exports.activate = context => context.subscriptions.push(v.commands.registerCommand('web.run', show));";
    const web = extension(p, 'web', `${show}\n${run}`, { activationEvents: ['onCommand:web.run'], main: undefined, browser: 'main.cjs',
      contributes: { commands: [{ command: 'web.run', title: 'Run' }] } });
    const h = await launch(t, p, node, web);
    const kind = shown ? 'object' : 'undefined';
    assert.deepEqual(await h.message(), [kind, kind]);
    h.command('web.run');
    assert.deepEqual(await h.message(), ['object', 'object']);
    const log = await h.stop();
    const lines = log.split('\n').filter(line => line.includes('looked for the global navigator'));
    assert.equal(lines.length, shown ? 0 : 1);
    if (!shown) assert.match(lines[0], /node.main\.cjs looked/);
  });
}
