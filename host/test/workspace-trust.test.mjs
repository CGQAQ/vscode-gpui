import assert from 'node:assert/strict';
import { mkdirSync, renameSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { displayPath, launch, project } from './helpers.mjs';

async function session(t, p) {
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'resource-trust', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.90.0' },
    enabledApiProposals: ['workspaceTrust'], activationEvents: ['onCommand:fixture.trust'], main: 'trust.cjs',
  }));
  writeFileSync(join(p.dir, 'trust.cjs'), `
    const { workspace, window, Uri, commands } = require('vscode');
    exports.activate = () => {
      let changes = 0;
      workspace.onDidChangeWorkspaceTrustedFolders(() => changes++);
      commands.registerCommand('fixture.trust', async (op, path) => {
        const uri = path && (path.startsWith('mem:') ? Uri.parse(path) : Uri.file(path));
        const value = op === 'workspace' ? await workspace.requestWorkspaceTrust()
          : op === 'request' ? await workspace.requestResourceTrust({ uri, message: 'Open repository' })
          : await workspace.isResourceTrusted(uri);
        window.showInformationMessage(JSON.stringify([value, changes]));
      });
    };
  `);
  const h = await launch(t, p, p.dir);
  const ask = (op, path) => h.send({ type: 'command', id: 'fixture.trust', args: [op, path] });
  async function check(op, path, value, changes = 0) {
    ask(op, path);
    assert.deepEqual(await h.message(), [value, changes]);
  }
  return { h, check, ask };
}

test('workspace trust follows real roots and their files, including new files but not links outside', async t => {
  const p = project(t);
  const second = join(p.dir, 'project-other');
  const file = join(p.dir, 'Team.code-workspace');
  mkdirSync(second);
  writeFileSync(file, '{}');
  const folders = [p.root, second].map((path, i) => ({ path, name: 'root' + i }));
  p.env = { CODE_GPUI_WORKSPACE_FILE: file, CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify(folders) };
  const { h, check } = await session(t, p);
  await check('workspace', undefined, true);
  for (const path of [file, p.root, p.path, second, join(second, 'new', 'child.js')]) {
    await check('check', path, true);
    await check('request', path, true);
  }
  for (const path of ['mem:/virtual', p.dir, join(p.dir, 'project-two')]) await check('check', path, false);
  await check('request', 'mem:/virtual', false);
  if (process.platform !== 'win32') {
    symlinkSync(p.dir, join(p.root, 'outside'));
    symlinkSync(join(p.dir, 'missing'), join(p.root, 'broken'));
    await check('check', join(p.root, 'outside', 'package.json'), false);
    await check('check', join(p.root, 'broken', 'new'), false);
  }
  renameSync(second, second + '-original');
  mkdirSync(second);
  await check('workspace', undefined, false);
  await check('check', second, false);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
});

test('resource trust prompts distinguish cancellation and denial and expire on restart', async t => {
  const p = project(t);
  const other = join(p.dir, 'separate');
  mkdirSync(other);
  const { h, check, ask } = await session(t, p);
  for (const [button, expected] of [[undefined, null], [1, false], [0, true]]) {
    await check('check', other, false);
    ask('request', other);
    const prompt = await h.next('modalMessage');
    assert.equal(prompt.level, 'warn');
    assert.equal(prompt.buttons[0].label, 'Do Not Trust');
    assert.match(prompt.text, /folder/);
    assert.ok(prompt.detail.includes(displayPath(other)));
    assert.ok(prompt.detail.includes('Open repository'));
    h.result(prompt, button, button !== undefined);
    assert.deepEqual(await h.message(), [expected, expected ? 1 : 0]);
  }
  await check('request', other, true, 1);
  await check('check', join(other, 'new.txt'), true, 1);
  await check('check', p.dir, false, 1);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
  const next = await session(t, p);
  await next.check('check', other, false);
  await next.h.stop();
});

test('a changed approval target is rejected and trusting a single file never grants its siblings', async t => {
  const p = project(t);
  const other = join(p.dir, 'one.js');
  const sibling = join(p.dir, 'two.js');
  writeFileSync(other, 'one');
  const { h, check, ask } = await session(t, p);
  ask('request', other);
  const prompt = await h.next('modalMessage');
  assert.match(prompt.text, /file/);
  renameSync(other, sibling);
  writeFileSync(other, 'two');
  h.result(prompt, 0);
  assert.deepEqual(await h.message(), [false, 0]);
  ask('request', other);
  h.result(await h.next('modalMessage'), 0);
  assert.deepEqual(await h.message(), [true, 1]);
  await check('check', other, true, 1);
  await check('check', sibling, false, 1);
  await h.stop();
});
