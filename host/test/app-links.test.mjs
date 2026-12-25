import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const say = async h => (await h.next('message')).text;

function extension(p, name, manifest, activate) {
  const dir = join(p.dir, name);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'package.json'), JSON.stringify({
    name, publisher: 'Local', version: '1.0.0', engines: { vscode: '^1.110.0' }, main: 'test.cjs', ...manifest,
  }));
  writeFileSync(join(dir, 'test.cjs'), "const v = require('vscode'); exports.activate = " + activate.toString());
  return dir;
}

test('a link reaches its extension only after the user agrees', async t => {
  const p = project(t);
  const owner = extension(p, 'owner', { displayName: 'Link Owner', activationEvents: ['onUri'] }, context => {
    v.window.showInformationMessage('started');
    context.subscriptions.push(v.window.registerUriHandler({
      handleUri: async uri => {
        const own = await v.env.asExternalUri(uri).then(() => 'resolved', () => 'local');
        v.window.showInformationMessage(`${uri.path} ${uri.query} ${own}`);
      },
    }));
  });
  const caller = extension(p, 'caller', { contributes: { commands: [{ command: 'caller.open', title: 'Open' }] } }, context => {
    context.subscriptions.push(v.commands.registerCommand('caller.open', async link => {
      v.window.showInformationMessage(`opened ${await v.env.openExternal(v.Uri.parse(link))}`);
    }));
  });
  const h = await launch(t, p, owner, caller);
  const link = 'code-gpui://Local.Owner/path?a=1';
  h.send({ type: 'command', id: 'caller.open', args: [link] });
  const asked = await h.next('extensionUri');
  assert.equal(asked.id, 'local.owner');
  assert.equal(asked.name, 'Link Owner');
  assert.match(asked.url, /^code-gpui:\/\/local\.owner\/path\?a/i);
  h.result(asked, false, false);
  // Nothing started, because a message of the owner would come first.
  assert.equal(await say(h), 'opened false');

  h.send({ type: 'command', id: 'caller.open', args: [link] });
  h.result(await h.next('extensionUri'), true);
  const texts = [await say(h), await say(h), await say(h)];
  assert.equal(texts[0], 'started');
  assert.deepEqual(texts.slice(1).sort(), ['/path a=1 resolved', 'opened true']);

  // No question about extensions that are not there.
  h.send({ type: 'command', id: 'caller.open', args: ['code-gpui://nobody.here/path'] });
  assert.match(await say(h), /nobody\.here is not installed/);
  assert.equal(await say(h), 'opened false');
  assert.ok(!h.pendingTypes().includes('extensionUri'));
  await h.stop();
});

test('a link to a file goes to the window, and own links name it', async t => {
  const p = project(t);
  const owner = extension(p, 'owner', { activationEvents: ['*'] }, async context => {
    context.subscriptions.push(v.window.registerUriHandler({ handleUri() {} }));
    const own = await v.env.asExternalUri(v.Uri.parse(v.env.uriScheme + '://local.owner/done?code=a'));
    v.window.showInformationMessage(own.toString(true));
    v.window.showInformationMessage('opened ' + await v.env.openExternal(v.Uri.parse('code-gpui://file/c:/a%20b.txt:3')));
    for (const link of ['code-gpui://settings/editor.fontSize', 'code-gpui:extension/some.one']) await v.env.openExternal(v.Uri.parse(link));
    await v.env.openExternal(await v.env.asExternalUri(v.Uri.file('/a b#.txt')));
  });
  p.env = { CODE_GPUI_WINDOW: '4711' };
  const h = await launch(t, p, owner);
  assert.equal(await say(h), 'code-gpui://local.owner/done?code=a&windowId=4711');
  assert.match((await h.next('appLink')).url, /^code-gpui:\/\/file\/c(:|%3A)\/a%20b\.txt(:|%3A)3$/);
  assert.equal(await say(h), 'opened true');
  assert.equal((await h.next('appLink')).url, 'code-gpui://settings/editor.fontSize');
  assert.equal((await h.next('appLink')).url, 'code-gpui:extension/some.one');
  assert.equal((await h.next('appLink')).url, 'code-gpui:workspace?file%3A%2F%2F%2Fa%2520b%2523.txt');
  await h.stop();
});

test('links in pages and files of extensions ask the same question', async t => {
  const p = project(t);
  const owner = extension(p, 'owner', { activationEvents: ['onUri'] }, context => {
    context.subscriptions.push(v.window.registerUriHandler({ handleUri: uri => v.window.showInformationMessage(uri.path) }));
  });
  const caller = extension(p, 'caller', { activationEvents: ['*'] }, () => {
    v.languages.registerDocumentLinkProvider('plaintext', {
      provideDocumentLinks: () => [new v.DocumentLink(new v.Range(0, 0, 0, 4), v.Uri.parse('code-gpui://local.owner/file'))],
    });
    v.window.createWebviewPanel('page', 'Page', v.ViewColumn.One, {}).webview.html = '<a href="code-gpui://local.owner/page">Go</a>';
  });
  const h = await launch(t, p, owner, caller);
  const panel = await h.next('panel');
  h.send({ type: 'webviewLink', id: panel.id, href: 'code-gpui://local.owner/page' });
  h.result(await h.next('extensionUri'), true);
  assert.equal(await say(h), '/page');

  const path = join(p.root, 'links.txt');
  h.send({ type: 'document', path, version: 1, active: true, dirty: true, text: 'here', languageId: 'plaintext', explicitLanguage: true });
  h.send({ type: 'documentLinks', path, session: 1, version: 1 });
  assert.equal((await h.next('documentLinks')).items.length, 1);
  h.send({ type: 'runDocumentLink', session: 1, index: 0, path, beside: false });
  h.result(await h.next('extensionUri'), true);
  assert.equal(await say(h), '/file');
  await h.stop();
});

test('the app knows what an extension needs and what its pack has', async t => {
  const p = project(t);
  const pack = extension(p, 'pack', { extensionPack: ['local.one', 3], extensionDependencies: ['local.base'] }, () => {});
  const base = extension(p, 'base', {}, () => {});
  const h = await launch(t, p, pack, base);
  const own = h.ready.extensions.find(item => item.id.toLowerCase() === 'local.pack');
  assert.deepEqual(own.pack, ['local.one']);
  assert.deepEqual(own.dependencies, ['local.base']);
  await h.stop();
});
