import assert from 'node:assert/strict';
import { existsSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const command = 'workbench.action.url.openUrl';

function extension(dir, code) {
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name: 'links', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + code.toString());
  return dir;
}

test('a typed address opens, and the next question starts with it', async t => {
  const p = project(t);
  const h = await launch(t, p);
  const ask = async (typed, last) => {
    h.command(command);
    const input = await h.next('pick');
    assert.deepEqual([input.options.prompt, input.initialValue ?? '', input.items], ['URL to open', last, undefined]);
    h.result(input, typed, typed !== undefined);
  };
  await ask(undefined, '');
  await ask(' https://example.org/a?b=%7E#c ', '');
  const page = await h.next('openExternal');
  assert.deepEqual([page.url, page.clicked], ['https://example.org/a?b=%7E#c', undefined]);
  h.result(page, true);
  await ask('http://example.org/', 'https://example.org/a?b=%7E#c');
  const plain = await h.next('openExternal');
  assert.equal(plain.url, 'http://example.org/');
  h.result(plain, false, false);
  await ask(fileUri(p.path), 'http://example.org/');
  const file = await h.next('open');
  assert.equal(file.path, p.path);
  h.result(file);
  await h.stop();

  // Another start of the same folder still knows it.
  const next = await launch(t, p);
  next.command(command);
  assert.equal((await next.next('pick')).initialValue, fileUri(p.path));
  await next.stop();
});

test('an address that is not a page runs nothing and is not remembered', async t => {
  const p = project(t);
  const h = await launch(t, p);
  for (const [typed, text] of [
    ['command:workbench.action.reloadWindow', 'Cannot open a URL that starts with command:'],
    ['javascript:alert(1)', 'Cannot open a URL that starts with javascript:'],
    ['example.org', 'Not a URL: example.org'],
    ['https://', 'Not a URL: https://'],
  ]) {
    h.command(command);
    const input = await h.next('pick');
    assert.equal(input.initialValue ?? '', '');
    h.result(input, typed);
    assert.equal((await h.next('error')).text, text);
  }
  assert.ok(!h.pendingTypes().some(type => ['open', 'openExternal'].includes(type)));
  await h.stop();
});

test('extensions see the settings and the commands for links', async t => {
  const p = project(t);
  const h = await launch(t, p, extension(p.dir, async () => {
    const settings = v.workspace.getConfiguration('workbench');
    const names = ['externalBrowser', 'trustedDomains.promptInTrustedWorkspace'];
    const all = await v.commands.getCommands(true);
    const ids = ['workbench.action.manageTrustedDomain', 'workbench.action.showWindowLog',
      'workbench.action.webview.openDeveloperTools', 'workbench.action.url.openUrl'];
    await v.window.showInformationMessage(JSON.stringify([names.map(name => settings.inspect(name).defaultValue),
      ids.map(id => all.includes(id))]));
    await v.commands.executeCommand(ids[0]);
  }));
  assert.deepEqual(await h.message(), [['', false], [true, true, true, true]]);
  assert.equal((await h.next('nativeCommand')).id, 'workbench.action.manageTrustedDomain');
  assert.ok(!existsSync(join(p.dir, 'state', 'trusted-domains.jsonc')));
  await h.stop();
});
