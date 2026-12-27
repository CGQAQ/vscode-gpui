import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project, tabless } from './helpers.mjs';

const names = ['configuration-editing', 'debug-auto-launch', 'debug-server-ready', 'extension-editing', 'git-base', 'grunt', 'gulp', 'jake',
  'markdown-math', 'merge-conflict', 'mermaid-markdown-features', 'npm', 'php-language-features', 'references-view', 'search-result', 'simple-browser', 'terminal-suggest'];

test('the small extensions of VS Code have their own names, titles and manifests', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: '*' };
  const h = await launch(t, p);
  assert.deepEqual(h.ready.extensions, []);
  assert.deepEqual(h.ready.builtins.map(e => e.id).sort(), ['gpui.javascript-debug', 'gpui.javascript-profiles', ...names.map(name => 'vscode.' + name)].sort());
  for (const builtin of h.ready.builtins) {
    assert.ok(builtin.name && !builtin.name.includes('%') && !builtin.description.includes('%'), builtin.id);
    const manifest = JSON.parse(readFileSync(join(builtin.path, 'package.json'), 'utf8'));
    assert.equal(manifest.aiKey, undefined);
    assert.ok(builtin.id.startsWith('gpui.') || manifest.icon && existsSync(join(builtin.path, manifest.icon)), builtin.id + ' has a picture');
    assert.ok(existsSync(join(builtin.path, manifest.main)), builtin.id);
  }
  const titles = new Map(h.ready.builtinCommands.map(({ id, title }) => [id, title]));
  assert.equal(titles.get('merge-conflict.accept.all-current'), 'Merge Conflict: Accept All Current');
  assert.equal(titles.get('references-view.findReferences'), 'References: Find All References');
  assert.equal(titles.get('npm.refresh'), 'Refresh');
  await h.stop();
});

test('one built-in extension can be turned off and stays in the list', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'merge-conflict,git-base', CODE_GPUI_DISABLED_EXTENSIONS: '["vscode.merge-conflict"]' };
  const h = await launch(t, p);
  assert.deepEqual(h.ready.builtins.map(e => e.id).sort(), ['vscode.git-base', 'vscode.merge-conflict']);
  assert.deepEqual(h.ready.inactive, []);
  assert.ok(!h.ready.builtinCommands.some(({ id }) => id.startsWith('merge-conflict.')));
  await h.stop();
});

test('commit messages, ignore files and saved searches have their languages, colors, folds, links and symbols', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'git-base,search-result' };
  const h = await launch(t, p);
  let version = 0, session = 0;
  const pos = (line, character) => ({ line, character });
  async function open(name, text, languageId) {
    const path = join(p.root, name);
    h.send({
      type: 'document', path, version: ++version, languageId: 'plaintext', text, dirty: false, active: true,
      anchor: pos(0, 0), activePosition: pos(0, 0),
    });
    assert.equal((await h.next('mode')).languageId, languageId);
    return { path, version };
  }
  async function ask(doc, type, reply = type, extra = {}) {
    h.send({ type, session: ++session, ...doc, ...extra });
    return h.next(reply);
  }

  const lines = ['Fix it', '', '# Please enter a message.', '# Changes to be committed:', '#\tmodified:   a.txt', 'diff --git a/a.txt b/a.txt', '+x'];
  const message = await open('COMMIT_EDITMSG', lines.join('\n'), 'git-commit');
  const { items } = await ask(message, 'foldingRanges');
  assert.deepEqual(items.map(({ start, end }) => [start, end]), [[2, 5], [5, 7]]);
  const colors = await ask(message, 'semanticTokens', 'semanticTokens', { start: pos(0, 0), end: pos(6, 2) });
  assert.ok(colors.data.length, 'The grammar has colors for comments.');

  await open('.gitignore', '# built\ntarget/\n', 'ignore');

  writeFileSync(join(p.root, 'a.txt'), 'greet print\n');
  const search = await open('old.code-search', '# Query: greet\n\n1 result - 1 file\n\na.txt:\n  1: greet print\n', 'search-result');
  const symbols = await ask(search, 'documentSymbols');
  assert.deepEqual(symbols.items.map(item => item.name), ['a.txt']);
  const links = await ask(search, 'documentLinks');
  assert.deepEqual(links.items.map(item => item.start.line), [4]);
  await h.stop();
});

test('the commands of the Simple Browser open tabs of the editor', { skip: tabless }, async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'pages', publisher: 'gpui', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './pages.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'pages.cjs'), `const { commands, Uri, window, workspace } = require('vscode');
    exports.activate = async () => {
      await commands.executeCommand('simpleBrowser.show', 'http://localhost:3000/a');
      await commands.executeCommand('simpleBrowser.api.open', Uri.parse('https://example.org/b?c=1'));
      await commands.executeCommand('simpleBrowser.show');
      const names = ['browser.openLocalhostLinks', 'externalUriOpeners'];
      const settings = workspace.getConfiguration('workbench');
      window.showInformationMessage(JSON.stringify(names.map(name => settings.inspect(name).defaultValue)));
    };`);
  p.env = { CODE_GPUI_BUILTIN_EXTENSIONS: 'simple-browser' };
  const h = await launch(t, p, p.dir);
  for (const url of ['http://localhost:3000/a', 'https://example.org/b?c=1']) {
    const tab = await h.next('browserTab');
    assert.deepEqual([tab.op, tab.url], ['open', url]);
    h.result(tab, undefined, false);
  }
  const empty = await h.next('nativeCommand');
  assert.equal(empty.id, 'workbench.action.browser.open');
  h.result(empty);
  assert.deepEqual(await h.message(), [false, {}]);
  await h.stop();
});
