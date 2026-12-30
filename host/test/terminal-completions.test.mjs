import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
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
  const complete = (session, commandLine, cursorIndex = commandLine.length) =>
    send('complete', { session, commandLine, cursorIndex, explicit: false });
  send('select');
  return { h, next, send, launchEvent, complete };
}

test('terminal provider registration, suggestions, files and disposal', async t => {
  const { h, next, launchEvent, complete } = await fixture(t);
  assert.deepEqual(launchEvent.completions, { triggers: ['-'] });
  complete(1, '🐈 -suffix', 4);
  const { items } = await next('completions');
  const { provider } = items[0];
  assert.match(provider, /^ext:/);
  assert.deepEqual(items, [
    { label: '--help', detail: '', note: 'Suggest', kind: 7, documentation: 'Show **help**', markdown: true, start: 3, end: 10, provider },
    { label: '--version', detail: '4', documentation: '', start: 3, end: 10, provider },
  ]);
  complete(2, 'ls t');
  const files = (await next('completions')).items;
  const separator = process.platform === 'win32' ? '\\' : '/';
  assert.deepEqual(files.map(i => [i.label, i.kind]), [
    ['.', 1], ['.' + separator + '.vscode' + separator, 1], ['.' + separator + 'test file.js', 0], ['.' + separator + 'test.js', 0],
    ['..' + separator, 1], ['~', 1],
  ]);
  assert.ok(files.every(i => i.start === 3 && i.end === 4));
  h.command('fixture.removeProvider');
  assert.equal((await next('completionProviders')).options, undefined);
  await h.stop();
});

test('terminal completion cancellation reaches the extension and discards stale answers', async t => {
  const { h, next, send, complete, launchEvent } = await fixture(t);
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

test('a shell of the workbench gets suggestions without being a terminal of extensions', async t => {
  const p = project(t);
  writeFileSync(join(p.root, 'test.js'), '');
  const h = await launch(t, p, 'test/terminal-completions-fixture');
  await h.next('menus');
  const send = (op, fields) => h.send({ type: 'terminal', op, ...fields });
  const next = async op => {
    const { event } = await h.next('terminal');
    assert.equal(event.op, op);
    assert.equal(event.own, true);
    return event;
  };
  send('shellReady', { shell: 'tcsh' });
  send('shellReady', { shell: 'bash' });
  assert.deepEqual((await next('triggers')).characters, null, 'the fixture is not there yet');
  h.command('fixture.count');
  assert.deepEqual((await next('triggers')).characters, ['-']);
  assert.equal((await h.next('message')).text, '0 terminals');
  const ask = (session, commandLine, more) => send('completeShell', { id: 77, session, commandLine, cursorIndex: commandLine.length,
    explicit: true, shell: 'bash', name: 'My shell', cwd: p.root, path: '/bin/bash', ...more });
  ask(1, 'git -');
  const answer = await next('completions');
  assert.deepEqual([answer.id, answer.session, answer.items[0].label, answer.items[0].note], [77, 1, '--help', 'My shell']);
  ask(2, 'folder');
  assert.equal((await next('completions')).items[0].detail, p.root);
  ask(20, 'variable', { env: { STAGE: 'test' } });
  const [variable] = (await next('completions')).items;
  assert.deepEqual([variable.label, variable.detail, variable.provider], ['test', 'true', answer.items[0].provider]);
  assert.match(variable.provider, /^ext:/);
  ask(3, 'wait');
  assert.equal((await h.next('message')).text, 'waiting');
  send('cancelShell', { session: 3 });
  assert.equal((await h.next('message')).text, 'canceled');
  ask(4, 'git -', { shell: 'nonsense' });
  ask(5, 'git\n-');
  ask(6, 'x');
  assert.equal((await next('completions')).session, 6);
  // A setting changes during the search. The answer comes nevertheless.
  ask(7, 'once');
  assert.equal((await h.next('message')).text, 'waiting');
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify({ 'editor.tabSize': 3 }));
  h.send({ type: 'settingsWritten' });
  assert.deepEqual((await next('triggers')).characters, ['-']);
  const late = await next('completions');
  assert.deepEqual([late.session, late.items[0].label], [7, '--help']);
  h.command('fixture.removeProvider');
  assert.equal((await next('triggers')).characters, null);
  await h.stop();
});

test('the suggestions of VS Code know commands, flags and folders', async t => {
  const p = project(t);
  mkdirSync(join(p.root, 'src'));
  const elsewhere = join(p.dir, 'elsewhere');
  mkdirSync(join(elsewhere, 'shared folder'), { recursive: true });
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'terminal-suggest', CDPATH: elsewhere };
  const h = await launch(t, p);
  await h.next('menus');
  // Windows has no such shell, which saves the time to ask it for its aliases.
  const shell = process.platform === 'win32' ? 'zsh' : 'bash';
  h.send({ type: 'terminal', op: 'shellReady', shell });
  const { event } = await h.next('terminal');
  assert.ok(event.characters.includes('/'), JSON.stringify(event));
  let session = 0;
  const ask = async (commandLine, env) => {
    h.send({ type: 'terminal', op: 'completeShell', id: 1, session: ++session, commandLine, cursorIndex: commandLine.length,
      explicit: true, shell, name: 'bash', cwd: p.root, env });
    const { event } = await h.next('terminal');
    assert.equal(event.session, session);
    return new Map(event.items.map(item => [item.label, item]));
  };
  const folders = await ask('cd ');
  const own = [...folders.values()].find(item => /^\.[/\\]+src[/\\]+$/.test(item.label));
  assert.equal(own?.kind, 1, [...folders.keys()].join());
  assert.ok([...folders.values()].some(item => item.detail === 'CDPATH' && item.label.includes('shared')), JSON.stringify([...folders.values()]));
  // The shell can have changed its variables.
  mkdirSync(join(p.dir, 'changed/later'), { recursive: true });
  const env = { PATH: process.env.PATH, CDPATH: join(p.dir, 'changed'), HOME: elsewhere, USERPROFILE: elsewhere };
  const changed = [...(await ask('cd ', env)).values()];
  assert.deepEqual(changed.filter(item => item.detail === 'CDPATH').map(item => /later/.test(item.label)), [true], JSON.stringify(changed));
  const home = [...(await ask('cd ~/', env)).values()];
  assert.ok(home.some(item => item.label.includes('shared')), JSON.stringify(home));
  // A folder without a dot counts from the folder of the shell as well.
  mkdirSync(join(p.root, 'src', 'src'));
  writeFileSync(join(p.root, 'src', 'main.js'), '');
  const inside = [...(await ask('less src/')).values()].map(item => item.label.replaceAll(/[\\/]+/g, '/'));
  for (const name of ['./src/src/', './src/main.js']) assert.ok(inside.includes(name), inside.join());
  const deeper = [...(await ask('less src/src/')).values()].map(item => item.label.replaceAll(/[\\/]+/g, '/'));
  assert.ok(deeper.includes('./src/src/') && !deeper.includes('./src/src/main.js'), deeper.join());
  const git = await ask('git st');
  assert.equal(git.get('status')?.kind, 2);
  assert.equal(git.get('status').suffix, ' [<pathspec>]');
  assert.equal((await ask('git commit --am')).get('--amend')?.kind, 7);
  const log = await h.stop(shell === 'zsh' ? /Error: spawn zsh ENOENT/g : undefined);
  // A shell tells its commands once, not at every key.
  if (shell === 'zsh') assert.equal(log.split('spawn zsh ENOENT').length, 2, log);
});

test('disabled terminal providers are omitted', async t => {
  const { h, launchEvent } = await fixture(t, { 'terminal.integrated.suggest.providers': { 'test.terminal-completions': false } });
  assert.equal(launchEvent.completions, undefined);
  await h.stop();
});

test('integrated terminals require a signed cwd and reject completion during execution', async t => {
  const { h, next, send, complete, launchEvent } = await fixture(t, {}, true);
  const nonce = launchEvent.secret;
  // Until the shell tells about its prompts nobody can ask.
  assert.equal(launchEvent.completions, undefined);
  send('pid', { pid: 5, shell: 'bash', integrated: true });
  const osc = text => '\x1b]633;' + text + '\x07';
  const write = data => send('shellOutput', { data: Buffer.from(data).toString('base64') });
  write(osc('P;Cwd=' + tmpdir() + ';' + nonce));
  assert.deepEqual((await next('completionProviders')).options, { triggers: ['-'] });
  complete(1, 'git');
  assert.equal((await next('completions')).items.length, 2);
  write(osc('E;git;' + nonce) + osc('C'));
  complete(2, 'git');
  assert.deepEqual((await next('completions')).items, []);
  await h.stop();
});
