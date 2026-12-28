import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const source = version => `
const vscode = require('vscode');
exports.activate = context => {
  context.subscriptions.push(vscode.commands.registerCommand('work.exit', () => {
    console.log('%s is still here', 'Extension');
    process.stdout.write('one line\\n');
    process.exit(3);
    vscode.window.showInformationMessage('Still here');
  }));
  return { version: ${version}, mode: context.extensionMode };
};
`;

/** An extension with this module for its tests, in a folder of this name. */
function extension(p, name, version, tests) {
  const root = join(p.dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({ name: 'work', publisher: 'local', version: version + '.0.0',
    engines: { vscode: '^1.150.0' }, main: './index.js', contributes: { commands: [{ command: 'work.exit', title: 'End all' }] } }));
  writeFileSync(join(root, 'index.js'), source(version));
  if (tests) writeFileSync(join(root, 'tests.js'), `const vscode = require('vscode');\n` + tests);
  return root;
}

function develop(p, root, tests, more) {
  p.env = { ...p.env, CODE_GPUI_DEVELOPMENT: JSON.stringify({ paths: [root], tests: tests && join(root, 'tests'), debugged: false, alone: false, ...more }) };
}

/** Runs these tests of an extension. */
async function run(t, tests, settings) {
  const p = project(t), root = extension(p, 'work', 1, tests);
  develop(p, root, true);
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  return launch(t, p, root);
}

const modern = `exports.run = async () => {
  const found = vscode.extensions.getExtension('local.work');
  const { mode } = await found.activate();
  console.log('mode %d', mode);
  if (mode !== vscode.ExtensionMode.Test) throw new Error('A wrong mode');
};`;

test('the tests of an extension run in its window', async t => {
  const h = await run(t, modern);
  assert.equal((await h.next('testsEnded')).code, 0);
  assert.match(await h.stop(), /^mode 3$/m);
});

test('the tests of an extension run in the host that it has', async t => {
  const h = await run(t, modern, { 'extensions.experimental.affinity': { 'local.work': 2 } });
  assert.equal((await h.next('testsEnded')).code, 0);
  assert.match(await h.stop(), /^mode 3$/m);
});

test('tests that fail say so in both ways that VS Code knows', async t => {
  let h = await run(t, `exports.run = (root, done) => { console.log('tests of ' + root); done(null, 2); };`);
  assert.equal((await h.next('testsEnded')).code, 1);
  assert.match(await h.stop(), /^tests of .*tests$/m);
  h = await run(t, `exports.run = async () => { throw new Error('two birds are missing'); };`);
  assert.equal((await h.next('testsEnded')).code, 1);
  assert.match(await h.stop(/^Error: two birds are missing$/m), /^Error: two birds are missing$/m);
  // A module without them is no success.
  h = await run(t, `exports.tests = [];`);
  assert.equal((await h.next('testsEnded')).code, 1);
  assert.match(await h.stop(/^Error: Path .*$/m), /does not point to a valid extension test runner/);
});

test('some tests end the whole host, and nothing else does', async t => {
  let h = await run(t, `exports.run = async () => { process.exit(4); };`);
  assert.deepEqual(await h.ended, [4, null]);
  const p = project(t), root = extension(p, 'work', 1);
  h = await launch(t, p, root);
  for (let i = 0; i < 2; i++) {
    h.command('work.exit');
    assert.equal((await h.told()).text, 'Still here');
  }
  const log = await h.stop(/^Error: An extension called.*$/gm);
  assert.equal(log.match(/^Error: An extension called process\.exit\(\) and this was prevented\.$/gm).length, 2);
  assert.equal(log.match(/^Extension is still here$/gm).length, 2);
  // Text for a stream arrives once.
  assert.equal(log.match(/^one line$/gm).length, 2);
});

test('an extension that somebody works on replaces the installed one', async t => {
  for (const newer of [true, false]) {
    const p = project(t), installed = extension(p, 'installed', 1), root = extension(p, 'work', 2);
    develop(p, root);
    p.env.CODE_GPUI_DISABLED_EXTENSIONS = '["local.work"]';
    const h = await launch(t, p, ...newer ? [root, installed] : [installed, root]);
    assert.deepEqual(h.ready.extensions.map(({ id, version }) => [id, version]), [['local.work', '2.0.0']]);
    assert.deepEqual(h.ready.inactive, []);
    await h.stop();
  }
  const p = project(t), installed = extension(p, 'installed', 1), other = extension(p, 'other', 2);
  await assert.rejects(launch(t, p, installed, other), /Duplicate extension local\.work/);
});
