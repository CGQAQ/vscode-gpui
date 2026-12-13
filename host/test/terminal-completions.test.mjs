import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t, settings = {}, shell = false) {
  const p = project(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  writeFileSync(join(p.root, 'test file.js'), '');
  writeFileSync(join(p.root, 'test.txt'), '');
  const h = await launch(t, p, 'test/terminal-completions-fixture');
  assert.equal((await h.next('menus')).palette['fixture.suggest'], 0xffffffff);
  const next = async op => {
    const { event } = await h.next('terminal');
    assert.equal(event.op, op);
    return event;
  };
  h.command('fixture.suggest');
  let launchEvent = await next('open');
  await next('show');
  await next('data');
  if (shell) {
    h.command('fixture.shell');
    launchEvent = await next('open');
  }
  const send = (op, fields) => h.send({ type: 'terminal', op, id: launchEvent.id, ...fields });
  const complete = (session, commandLine, cursorIndex = commandLine.length, trigger = false) =>
    send('complete', { session, commandLine, cursorIndex, trigger });
  send('select');
  return { h, next, send, launchEvent, complete };
}

test('terminal provider registration, explicit and trigger suggestions, resource requests and disposal', async t => {
  const { h, next, launchEvent, complete } = await fixture(t, { 'terminal.integrated.suggest.suggestOnTriggerCharacters': true });
  assert.deepEqual(launchEvent.completions.triggers, ['-']);
  h.command('workbench.action.terminal.triggerSuggest');
  await next('triggerSuggest');
  complete(1, '🐈 -suffix', 4, true);
  const { items } = await next('completions');
  assert.deepEqual(items, [
    { label: '--help', detail: 'Suggest', kind: 7, documentation: 'Show **help**', start: 3, end: 10 },
    { label: '--version', detail: '4', documentation: '', start: 3, end: 10 },
  ]);
  complete(2, 'git', 3, true);
  assert.deepEqual((await next('completions')).items, []);
  complete(3, 'ls t');
  const files = (await next('completions')).items;
  assert.deepEqual(files.map(i => i.label).sort(), [process.platform === 'win32' ? 'test file.js' : 'test\\ file.js', 'test.js'].sort());
  assert.ok(files.every(i => i.kind === 0 && i.start === 3 && i.end === 4));
  h.command('fixture.removeProvider');
  assert.equal((await next('completionProviders')).options, undefined);
  await h.stop();
});

test('terminal completion cancellation reaches the extension and discards stale answers', async t => {
  const { h, next, send, complete, launchEvent } = await fixture(t);
  assert.deepEqual(launchEvent.completions.triggers, []);
  complete(1, 'wait');
  assert.equal((await h.next('message')).text, 'waiting');
  complete(2, 'git');
  assert.equal((await h.next('message')).text, 'canceled');
  assert.equal((await next('completions')).session, 2);
  complete(3, 'wait');
  assert.equal((await h.next('message')).text, 'waiting');
  send('cancelCompletion', { session: 3 });
  assert.equal((await h.next('message')).text, 'canceled');
  complete(4, 'wait');
  assert.equal((await h.next('message')).text, 'waiting');
  h.command('fixture.removeProvider');
  assert.equal((await h.next('message')).text, 'canceled');
  await next('completionProviders');
  await h.stop();
});

test('disabled terminal providers are omitted', async t => {
  const { h, launchEvent } = await fixture(t, { 'terminal.integrated.suggest.providers': { 'test.terminal-completions': false } });
  assert.equal(launchEvent.completions, undefined);
  await h.stop();
});

test('integrated terminals require a signed cwd and reject completion during execution', { skip: process.platform === 'win32' }, async t => {
  const { h, next, send, complete, launchEvent } = await fixture(t, {}, true);
  const nonce = launchEvent.integration.env.VSCODE_NONCE;
  const osc = text => '\x1b]633;' + text + '\x07';
  const write = data => send('shellOutput', { data: Buffer.from(data).toString('base64') });
  complete(1, 'git');
  assert.deepEqual((await next('completions')).items, []);
  write(osc('P;Cwd=/tmp;' + nonce));
  complete(2, 'git');
  assert.equal((await next('completions')).items.length, 2);
  write(osc('E;git;' + nonce) + osc('C'));
  complete(3, 'git');
  assert.deepEqual((await next('completions')).items, []);
  await h.stop();
});
