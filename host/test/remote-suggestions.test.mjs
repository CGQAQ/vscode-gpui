// Suggestions in the terminals of a window whose folder is on "another
// computer". An extension over there names them, and its files come from there.
import assert from 'node:assert/strict';
import { cpSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { displayPath, launch, project } from './helpers.mjs';

const server = await buildServer(), windows = process.platform === 'win32';
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;

const CODE = `const { TerminalCompletionList, window } = require('vscode');
exports.activate = context => {
  const pathSeparator = require('node:path').sep;
  context.subscriptions.push(window.registerTerminalCompletionProvider({
    async provideTerminalCompletions(terminal, { commandLine, cursorIndex }) {
      if (commandLine === 'who') {
        const { cwd } = terminal.shellIntegration;
        return [{ label: process.env.CODE_GPUI_SIDE, detail: [terminal.name, terminal.state.shell, cwd.scheme, cwd.fsPath].join(), replacementRange: [0, 3] }];
      }
      return new TerminalCompletionList([], { cwd: terminal.shellIntegration.cwd, showFiles: true, showDirectories: true, pathSeparator });
    },
  }, '-'));
};`;

/** A window with an extension over there and a shell of the user in front. */
async function start(t, id, builtin, fill) {
  const p = project(t);
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), far = join(p.dir, 'far'), files = join(there, 'files');
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  for (const folder of ['files/deep/inner', 'home/mine', 'server']) mkdirSync(join(there, folder), { recursive: true });
  for (const file of ['files/notes.txt', 'files/deep/two words.txt']) writeFileSync(join(there, file), 'text\n');
  // The same names on this computer must not show.
  writeFileSync(join(p.root, 'of this computer.txt'), '');
  const installed = join(there, 'server/extensions', id);
  for (const folder of [far, installed]) fill(folder);
  p.env = {
    CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted: true,
      folder: { uri: address(files), name: 'files' },
      far: { first: 1, extensions: [{ location: address(installed), builtin }] } }),
  };
  const h = await launch(t, p, join(import.meta.dirname, 'remote-fixture'), far);
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const send = (op, fields) => h.send({ type: 'terminal', op, ...fields });
  const next = async op => {
    for (;;) {
      const { event } = await h.next('terminal');
      if (event.op === op) return event;
    }
  };
  send('shellOpened', { id: 7, own: true, name: 'My shell', path: '/bin/zsh', args: [], cwd: null, shell: 'zsh', pid: 5, secret: 'abc', env: null, rows: 24, columns: 80 });
  send('select', { id: 7, own: true });
  const mark = text => Buffer.from(`\x1b]633;${text};abc\x07`).toString('base64');
  const shown = displayPath(files);
  send('shellOutput', { id: 7, own: true, data: mark('P;Cwd=' + shown.replaceAll('\\', '\\\\')) });
  send('shellReady', { shell: 'zsh' });
  let triggers;
  while (!triggers) triggers = (await next('triggers')).characters;
  let session = 0;
  const ask = async (commandLine, more) => {
    send('completeShell', { id: 7, session: ++session, commandLine, cursorIndex: commandLine.length, explicit: true,
      shell: 'zsh', name: 'My shell', cwd: address(files), path: '/bin/zsh', env: null, ...more });
    const answer = await next('completions');
    assert.deepEqual([answer.id, answer.own, answer.session], [7, true, session]);
    return new Map(answer.items.map(item => [item.label.replaceAll('\\ ', ' ').replace(/\\+/g, '/'), item]));
  };
  return { h, there, files, shown, triggers, ask };
}

test('an extension over there suggests files of its computer', async t => {
  const manifest = { publisher: 'test', name: 'words', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './main.cjs',
    enabledApiProposals: ['terminalCompletionProvider'], activationEvents: ['onStartupFinished'] };
  const { h, there, files, shown, triggers, ask } = await start(t, 'test.words-1.0.0', false, folder => {
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, 'package.json'), JSON.stringify(manifest));
    writeFileSync(join(folder, 'main.cjs'), CODE);
  });
  assert.deepEqual(triggers, ['-']);
  const [who] = (await ask('who')).values();
  assert.equal(who.label, 'there');
  assert.equal(displayPath(who.detail.split(',')[3]), displayPath(files));
  assert.deepEqual(who.detail.split(',').slice(0, 3), ['My shell', 'zsh', 'file']);
  const all = await ask('cat ');
  assert.ok(all.has('./notes.txt') && all.has('./deep/'), [...all.keys()].join());
  assert.ok(![...all.keys()].some(name => name.includes('of this computer')));
  // Details show the path as it is written over there.
  const upper = displayPath(join(files, 'notes.txt'));
  assert.equal(all.get('./notes.txt').detail, upper);
  assert.ok((await ask('cat deep/')).has('./deep/two words.txt'));
  const whole = shown.replaceAll('\\', '/').replaceAll(' ', '\\ ');
  assert.ok([...(await ask(`cat ${whole}/deep/`)).keys()].some(name => name.endsWith('/deep/inner/')));
  // The shell can say where its home is. Otherwise the server does.
  const home = join(there, 'home');
  const mine = await ask('cd ~/', { env: { HOME: home, USERPROFILE: home } });
  assert.ok(mine.has('~/mine/'), [...mine.keys()].join());
  // A program of this folder has to be one that can run.
  assert.equal((await ask('./')).has('./notes.txt'), windows);
  await h.stop();
});

test('the suggestions of VS Code work in shells over there', async t => {
  const { h, triggers, ask } = await start(t, 'vscode.terminal-suggest', true,
    folder => cpSync(join(import.meta.dirname, '../dist/extensions/terminal-suggest'), folder, { recursive: true }));
  assert.ok(triggers.includes('/'), triggers.join());
  const folders = await ask('cd ');
  assert.equal(folders.get('./deep/')?.kind, 1, [...folders.keys()].join());
  assert.ok((await ask('less deep/')).has('./deep/two words.txt'));
  assert.equal((await ask('git st')).get('status')?.kind, 2);
  assert.equal((await ask('git commit --am')).get('--amend')?.kind, 7);
  // Windows has no such shell, so nobody can ask it for its aliases.
  await h.stop(process.platform === 'win32' ? /Error: spawn zsh ENOENT/g : undefined);
});
