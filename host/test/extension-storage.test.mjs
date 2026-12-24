import assert from 'node:assert/strict';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

function extension(p) {
  const root = join(p.dir, 'keeper');
  if (existsSync(root)) return root;
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({ publisher: 'gpui', name: 'keeper', version: '1.0.0', main: './index.js',
    engines: { vscode: '^1.95.0' }, activationEvents: ['*'],
    contributes: { commands: ['read', 'write'].map(name => ({ command: 'keep.' + name, title: name })) } }));
  writeFileSync(join(root, 'index.js'), `const { commands, window } = require('vscode');
exports.activate = ({ globalState, workspaceState, globalStorageUri }) => {
  const show = () => window.showInformationMessage(JSON.stringify([globalState.get('bird', ''), workspaceState.get('bird', ''), globalStorageUri.fsPath]));
  commands.registerCommand('keep.read', show);
  commands.registerCommand('keep.write', async text => {
    await globalState.update('bird', text);
    await workspaceState.update('bird', text);
    show();
  });
};`);
  return root;
}

async function start(t, p, profile) {
  p.env = { CODE_GPUI_USER_STATE: profile && join(p.dir, 'state/profiles', profile, 'state') };
  const h = await launch(t, p, extension(p));
  const run = async (name, ...args) => { h.send({ type: 'command', id: 'keep.' + name, args }); return h.message(); };
  return { read: () => run('read'), write: text => run('write', text), stop: () => h.stop() };
}

test('each profile keeps what extensions store, and an older one begins with that of Default', async t => {
  const p = project(t);
  const first = await start(t, p);
  const [, , folder] = await first.write('owl');
  await first.stop();

  const older = await start(t, p, 'a1');
  // The workspace and the files are the same for all profiles.
  assert.deepEqual(await older.read(), ['owl', 'owl', folder]);
  await older.write('wren');
  await older.stop();
  mkdirSync(join(p.dir, 'state/profiles/b2/state'), { recursive: true });
  const fresh = await start(t, p, 'b2');
  assert.deepEqual((await fresh.read()).slice(0, 2), ['', 'wren']);
  await fresh.stop();
  const again = await start(t, p);
  assert.equal((await again.read())[0], 'owl');
  await again.stop();
  const later = await start(t, p, 'a1');
  assert.equal((await later.read())[0], 'wren');
  await later.stop();
});

test('windows see what extensions store in another one', async t => {
  const p = project(t), other = join(p.dir, 'other');
  mkdirSync(other);
  const [one, two] = [await start(t, p), await start(t, { ...p, root: other })];
  await one.read();
  await two.read();
  const arrives = async (window, text) => {
    for (let i = 0; i < 100; i++) {
      if ((await window.read())[0] === text) return;
      await new Promise(done => setTimeout(done, 50));
    }
    assert.fail('Missing ' + text);
  };
  await one.write('owl');
  await arrives(two, 'owl');
  await two.write('wren');
  await arrives(one, 'wren');
  await one.stop();
  await two.stop();
});
