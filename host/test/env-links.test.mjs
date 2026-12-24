import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function start(t, activate) {
  const p = project(t);
  const dir = join(p.dir, 'links');
  mkdirSync(dir);
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name: 'links', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
    contributes: { commands: [{ command: 'links.run', title: 'Run' }] },
  }));
  writeFileSync(join(dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  const h = await launch(t, p, dir);
  return { h, run: (...args) => h.send({ type: 'command', id: 'links.run', args }) };
}

test('an extension can open a link of any program, and a page only links of pages', async t => {
  const { h, run } = await start(t, () => {
    const page = v.window.createWebviewPanel('page', 'Page', v.ViewColumn.One, {});
    page.webview.html = '<a href="zoommtg://join?id=1">Go</a>';
    v.commands.registerCommand('links.run', async link => {
      const opened = await v.env.openExternal(v.Uri.parse(link)).then(String, error => 'refused ' + (error.message ?? error));
      v.window.showInformationMessage(opened);
    });
  });
  const page = await h.next('panel');
  for (const [link, url] of [
    ['zoommtg://join.example/start?id=1&name=a%20b', 'zoommtg://join.example/start?id=1&name=a%20b'],
    ['ms-settings:display', 'ms-settings:display'],
    ['mailto:someone@example.org?subject=Hello%20there', 'mailto:someone@example.org?subject=Hello%20there'],
    ['file:///tmp/a%20b.pdf', 'file:///tmp/a%20b.pdf'],
    ['https://example.org/a?b=c#d', 'https://example.org/a?b=c#d'],
  ]) {
    run(link);
    const asked = await h.next('openExternal');
    assert.equal(decodeURIComponent(asked.url), decodeURIComponent(url));
    assert.equal(asked.clicked, undefined);
    h.result(asked, true);
    assert.equal((await h.next('message')).text, 'true');
  }
  run('command:workbench.action.reloadWindow');
  assert.match((await h.next('message')).text, /^refused Invalid scheme/);
  run('https://name:secret@example.org/');
  assert.equal((await h.next('message')).text, 'false');
  h.send({ type: 'webviewLink', id: page.id, href: 'zoommtg://join?id=1' });
  h.send({ type: 'webviewLink', id: page.id, href: 'https://example.org/clicked' });
  const clicked = await h.next('openExternal');
  assert.deepEqual([clicked.url, clicked.clicked], ['https://example.org/clicked', true]);
  h.result(clicked, true);
  await h.stop();
});

test('other programs get links that lead back to this window', async t => {
  const { h, run } = await start(t, context => {
    context.subscriptions.push(v.workspace.registerFileSystemProvider('shelf', {
      onDidChangeFile: () => ({ dispose() {} }), watch: () => ({ dispose() {} }),
      stat() {}, readDirectory: () => [], createDirectory() {}, readFile() {}, writeFile() {}, delete() {}, rename() {},
    }));
    v.commands.registerCommand('links.run', async link => {
      const found = await v.env.asExternalUri(v.Uri.parse(link)).then(uri => uri.toString(true), error => error.message);
      v.window.showInformationMessage(found);
    });
  });
  for (const [link, found] of [
    ['http://localhost:3000/a?b#c', 'http://localhost:3000/a?b#c'],
    ['code-gpui://nobody.handles/this?a=1', 'code-gpui://nobody.handles/this?a=1'],
    ['file:///tmp/a.txt', 'code-gpui:workspace?file:///tmp/a.txt'],
    ['shelf:/a.txt', 'code-gpui:workspace?shelf:/a.txt'],
    ['unknown:/a.txt', 'Could not resolve external URI: unknown:/a.txt'],
  ]) {
    run(link);
    assert.equal((await h.next('message')).text, found);
  }
  await h.stop(/Error: Could not resolve external URI: unknown:\/a\.txt/g);
});

test('extensions know the shell of new terminals', async t => {
  const { h } = await start(t, () => {
    v.env.onDidChangeShell(path => v.window.showInformationMessage(`${path} ${path === v.env.shell}`));
    v.window.showInformationMessage(v.env.shell);
  });
  const usual = (await h.next('message')).text;
  assert.ok(usual);
  h.send({ type: 'defaultShell', name: 'fish', path: '/usr/bin/fish', args: ['-l'] });
  assert.equal((await h.next('message')).text, '/usr/bin/fish true');
  // The same program again is no change.
  h.send({ type: 'defaultShell', name: 'Other', path: '/usr/bin/fish' });
  h.send({ type: 'defaultShell' });
  assert.equal((await h.next('message')).text, usual + ' true');
  await h.stop();
});
