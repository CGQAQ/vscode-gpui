import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

async function setup(t) {
  const p = project(t);
  const fixture = join(p.dir, 'api');
  mkdirSync(fixture);
  writeFileSync(join(fixture, 'package.json'), JSON.stringify({
    name: 'encoding', publisher: 'gpui', version: '1.0.0', engines: { vscode: '^1.100.0' },
    main: './extension.cjs', contributes: { commands: [{ command: 'test.encoding', title: 'Encoding' }] },
  }));
  writeFileSync(join(fixture, 'extension.cjs'), `
    const v = require('vscode');
    exports.activate = () => {
      const changes = [];
      v.workspace.onDidChangeTextDocument(e => changes.push(e.document.encoding));
      v.commands.registerCommand('test.encoding', async (paths, offset) => {
        if (!paths) {
          const encoding = v.window.activeTextEditor.document.encoding;
          return v.window.showInformationMessage(JSON.stringify({ encoding, changes: changes.splice(0) }));
        }
        const edit = new v.WorkspaceEdit();
        for (const file of paths) edit.insert(v.Uri.file(file), new v.Position(0, offset), '!');
        const ok = await v.workspace.applyEdit(edit);
        return v.window.showInformationMessage(JSON.stringify(ok));
      });
    };`);
  const h = await launch(t, p, fixture);
  const edit = (paths, offset) => h.send({ type: 'command', id: 'test.encoding', args: [paths, offset] });
  return { p, h, edit };
}

test('TextDocument.encoding is initialized and notifies listeners on encoding-only reloads', async t => {
  const { p, h } = await setup(t);
  const snapshot = { type: 'document', path: p.path, version: 1, languageId: 'javascript',
    text: 'same', dirty: false, active: true };
  for (const [i, encoding] of ['utf16le', 'utf16be', 'utf8bom', 'utf8'].entries()) {
    h.send({ ...snapshot, encoding });
    h.command('test.encoding');
    assert.deepEqual(await h.message(), { encoding, changes: i ? [encoding] : [] });
  }
  await h.stop();
});

test('Closed-file edits use BOM-free positions and preserve raw snapshots for both UTF-16 byte orders and UTF-8', async t => {
  const { p, h, edit } = await setup(t);
  const original = '\uFEFF🍎x\r\n';
  const text = '🍎!x\r\n';
  const paths = ['le', 'be', 'bom', 'plain'].map(name => join(p.root, name));
  writeFileSync(paths[0], Buffer.from(original, 'utf16le'));
  writeFileSync(paths[1], Buffer.from(original, 'utf16le').swap16());
  writeFileSync(paths[2], original);
  writeFileSync(paths[3], original.slice(1));
  edit(paths, 2);
  const request = await h.next('workspaceEdit');
  assert.deepEqual(request.changes, [
    { path: paths[0], original, text, encoding: 'utf16le' },
    { path: paths[1], original, text, encoding: 'utf16be' },
    { path: paths[2], original, text },
    { path: paths[3], original: original.slice(1), text },
  ]);
  h.result(request);
  assert.equal(await h.message(), true);
  await h.stop();
});

test('A malformed or binary file rejects the whole workspace edit before requesting any changes', async t => {
  const { p, h, edit } = await setup(t);
  const bad = join(p.root, 'bad');
  for (const bytes of [
    [0xc3], [0x61, 0], [0xff, 0xfe, 0x61], [0xfe, 0xff, 0xd8, 0], [0xff, 0xfe, 0, 0xdc], [0xfe, 0xff, 0, 0],
  ]) {
    writeFileSync(bad, Buffer.from(bytes));
    edit([p.path, bad], 0);
    assert.equal(await h.message(), false);
  }
  await h.stop();
});

test('Local diffs decode UTF-16 and strip exactly one BOM', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/diff-fixture'));
  const other = join(p.root, 'right');
  writeFileSync(p.path, Buffer.from('\uFEFF\uFEFF🍎', 'utf16le'));
  writeFileSync(other, Buffer.from('\uFEFF你好', 'utf16le').swap16());
  h.send({ type: 'command', id: 'test.diff', args: [p.path, other].map(path => pathToFileURL(path).href) });
  const request = await h.next('diff');
  assert.equal(request.before, '\uFEFF🍎');
  assert.equal(request.after, '你好');
  h.result(request);
  await h.stop();
});
