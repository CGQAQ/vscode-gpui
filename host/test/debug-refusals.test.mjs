// What the user hears when debugging can't start.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileUri, launch, project } from './helpers.mjs';

const OPEN = "Open 'launch.json'";

async function setup(t, config) {
  const p = project(t);
  const file = join(p.root, '.vscode', 'launch.json');
  mkdirSync(join(p.root, '.vscode'));
  const configurations = [{ name: 'One', type: 'picky', request: 'launch', ...config }];
  if (config) writeFileSync(file, JSON.stringify({ configurations }));
  const h = await launch(t, p, resolve('test/refusing-debug-fixture'));
  /** An extension starts it and hears whether it runs. */
  const start = (name = 'One') => h.send({ type: 'command', id: 'picky.start', args: [name] });
  const until = async kind => {
    for (;;) {
      const { update } = await h.next('debug');
      if (update.kind === kind) return update;
    }
  };
  return { h, p, file, folder: fileUri(p.root), start, until };
}

const failing = (command, error) => ({ fails: { [command]: { message: 'Plain text', error } } });

test('an adapter names its problem, a help page and values in the text', async t => {
  const { h, start } = await setup(t, failing('launch', {
    id: 1, format: 'No {what} in {place}', variables: { what: 'program' }, url: 'https://example.com/help', urlLabel: 'Read more',
  }));
  start();
  assert.deepEqual(await h.refused('No program in {place}', 'Read more'), ['Read more', OPEN]);
  const { url } = await h.next('openExternal');
  assert.equal(url, 'https://example.com/help');
  await h.stop();
});

test('a help page without a name, and a command instead of the file', async t => {
  const { h, start, file } = await setup(t, failing('initialize', { id: 1, format: 'Too old', url: 'https://example.com/' }));
  start();
  assert.deepEqual(await h.refused('Too old'), ['More Info', OPEN]);
  assert.deepEqual(await h.message(), { started: false });
  const [config] = JSON.parse(readFileSync(file, 'utf8')).configurations;
  config.fails.initialize.error.url = 'command:picky.help?' + encodeURIComponent('["setup"]');
  writeFileSync(file, JSON.stringify({ configurations: [config] }));
  start();
  assert.deepEqual(await h.refused('Too old', 'More Info'), ['More Info']);
  const heard = [await h.message(), await h.message()];
  assert.ok(heard.some(({ topic }) => topic === 'setup') && heard.some(({ started }) => started === false), JSON.stringify(heard));
  await h.stop();
});

test('an adapter can tell the user itself, and its last lines show', async t => {
  const { h, start, until } = await setup(t, { ...failing('launch', { id: 1, format: 'Quiet', showUser: false }), says: 'It is over' });
  start();
  assert.equal((await until('output')).text, 'It is over');
  await until('revealConsole');
  assert.deepEqual(await h.message(), { started: false });
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  await h.stop();
});

test('a problem while the program runs shows if the adapter wants that', async t => {
  const { h, start } = await setup(t, failing('threads', { id: 1, format: 'No {0}', variables: { 0: 'threads' }, showUser: true }));
  start();
  assert.equal((await h.next('error')).text, 'No threads');
  await h.stop(/Error: No threads/g);
});

test('a value that is not there, and a configuration without a name in the file', async t => {
  const { h, start } = await setup(t, { program: '${workspaceFolder:Missing}/a' });
  start();
  assert.deepEqual(await h.refused(/Missing/), [OPEN]);
  assert.deepEqual(await h.message(), { started: false });
  start({ name: 'Made up', type: 'picky', request: 'launch', program: '${workspaceFolder:Missing}/a' });
  assert.deepEqual(await h.refused(/Missing/), []);
  assert.deepEqual(await h.message(), { started: false });
  // Nothing has the name, so the extension hears that.
  start('Two');
  assert.match((await h.message()).message, /launch\.json/);
  await h.stop();
});

test('without a debugger for it, the dialog looks for one', async t => {
  const { h, start } = await setup(t, { type: 'else' });
  start();
  assert.deepEqual(await h.refused("Configured debug type 'else' is not supported.", 'Install else Extension'), ['Install else Extension', OPEN]);
  assert.deepEqual((({ id, arg }) => ({ id, arg }))(await h.next('nativeCommand')), { id: 'debug.installAdditionalDebuggers', arg: 'else' });
  await h.stop();
});

test('the button opens the file', async t => {
  const { h, file, start } = await setup(t, { request: 'other' });
  start();
  assert.deepEqual(await h.refused("Attribute 'request' has an unsupported value 'other' in the chosen debug configuration.", OPEN), [OPEN]);
  const open = await h.next('open');
  assert.equal(open.path, file);
  h.result(open, undefined, false);
  await h.stop(/Error: .*/);
});

for (const step of ['first', 'last']) {
  test(`an extension that gives nothing has told all, and one that gives null wants the file: ${step}`, async t => {
    const { h, file, start } = await setup(t, { [step]: 'nothing' });
    start();
    assert.deepEqual(await h.message(), { started: false });
    writeFileSync(file, readFileSync(file, 'utf8').replace('nothing', 'null'));
    start();
    assert.deepEqual(await h.message(), { started: false });
    const open = await h.next('open');
    assert.deepEqual([open.path, open.preserveFocus], [file, true]);
    h.result(open, undefined, false);
    await h.stop(/Error: .*/);
  });
}

test('a problem at the end of the preparations opens the file after the dialog', async t => {
  const { h, file, start } = await setup(t, { last: 'error' });
  start();
  assert.deepEqual(await h.refused('No program in One'), [OPEN]);
  const open = await h.next('open');
  assert.equal(open.path, file);
  h.result(open, undefined, false);
  await h.stop(/Error: .*/);
});

test('without a file, the debugger that wants one suggests what is in it', async t => {
  const { h, file, start } = await setup(t);
  start({ name: 'Made up', type: 'picky', request: 'launch', first: 'null' });
  const open = await h.next('open');
  assert.equal(open.path, file);
  assert.ok(existsSync(file) && readFileSync(file, 'utf8').includes('"name": "Suggested"'));
  h.result(open, undefined, false);
  await h.stop(/Error: .*/);
});
