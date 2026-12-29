import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function start(t) {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'reader', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'reader.cjs',
    contributes: { commands: ['read', 'state', 'symbols', 'save', 'edit', 'language', 'number', 'twice'].map(id => ({ command: 'reader.' + id, title: id })) },
  }));
  writeFileSync(join(p.dir, 'reader.cjs'), `
    const v = require('vscode');
    exports.activate = () => {
      const seen = [], docs = new Map();
      const name = doc => doc.uri.path.split('/').pop();
      v.workspace.onDidOpenTextDocument(doc => seen.push('open ' + name(doc)));
      v.workspace.onDidCloseTextDocument(doc => seen.push('close ' + name(doc)));
      v.workspace.onDidChangeTextDocument(({ document: doc, contentChanges: list }) =>
        seen.push('change ' + name(doc) + ' ' + list.length));
      const report = value => v.window.showInformationMessage(JSON.stringify(value));
      const uri = file => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, file);
      v.languages.registerDocumentSymbolProvider('javascript', { provideDocumentSymbols: doc =>
        [new v.SymbolInformation(doc.getText().trim(), 12, '', new v.Location(doc.uri, new v.Range(0, 0, 0, 1)))] });
      v.commands.registerCommand('reader.read', async file => {
        try {
          const doc = await v.workspace.openTextDocument(uri(file));
          docs.set(file, doc);
          report([doc.getText(), doc.languageId, doc.version, doc.encoding, v.window.tabGroups.all.flatMap(g => g.tabs).length,
            v.workspace.textDocuments.filter(d => d === doc).length]);
        } catch (error) { report(error.message); }
      });
      v.commands.registerCommand('reader.state', file => {
        const doc = docs.get(file);
        report([doc.getText(), doc.isClosed, doc.isDirty, v.workspace.textDocuments.includes(doc), ...seen.splice(0)]);
      });
      v.commands.registerCommand('reader.symbols', async file =>
        report((await v.commands.executeCommand('vscode.executeDocumentSymbolProvider', uri(file))).map(s => s.name)));
      v.commands.registerCommand('reader.language', async file =>
        report((await v.languages.setTextDocumentLanguage(docs.get(file), 'python')).languageId));
      v.commands.registerCommand('reader.save', file => docs.get(file).save().then(report));
      v.commands.registerCommand('reader.edit', async file => {
        const edit = new v.WorkspaceEdit();
        edit.insert(uri(file), new v.Position(0, 0), 'new ');
        report(await v.workspace.applyEdit(edit));
      });
      v.commands.registerCommand('reader.number', file => report([docs.get(file).version, docs.get(file).isReadonly]));
      v.commands.registerCommand('reader.twice', async file => {
        const insert = text => {
          const edit = new v.WorkspaceEdit();
          edit.insert(uri(file), new v.Position(0, 0), text);
          return edit;
        };
        const steps = [insert('a '), insert('b ')].map(edit => v.workspace.applyEdit(edit));
        report(await Promise.all(steps));
      });
    };
  `);
  const h = await launch(t, p, p.dir);
  const run = (id, file) => h.send({ type: 'command', id: 'reader.' + id, args: [file] });
  return { p, h, run, file: join(p.root, 'one.js') };
}

test('openTextDocument reads a file without a tab and shows its changes', async t => {
  const { p, h, run, file } = await start(t);
  writeFileSync(file, 'one\n');
  run('read', 'one.js');
  assert.deepEqual(await h.message(), ['one\n', 'javascript', 1, 'utf8', 0, 1]);
  run('symbols', 'one.js');
  assert.deepEqual(await h.message(), ['one']);
  run('save', 'one.js');
  assert.equal(await h.message(), true);
  writeFileSync(file, 'two\n');
  for (let i = 0, text; text !== 'two\n'; i++) {
    assert.ok(i < 100, 'The change of the file arrived');
    await new Promise(resolve => setTimeout(resolve, 50));
    run('state', 'one.js');
    const [now, closed, dirty, listed] = await h.message();
    assert.deepEqual([closed, dirty, listed], [false, false, true]);
    text = now;
  }
  run('read', 'missing.js');
  assert.match(await h.message(), /^cannot open file:.*missing\.js\. Detail: /);
  writeFileSync(join(p.root, 'data.bin'), Buffer.from([1, 0, 2, 0]));
  run('read', 'data.bin');
  assert.match(await h.message(), /seems to be binary/);
  assert.ok(!h.pendingTypes().includes('open'));
  await h.stop();
});

test('an edit opens the file, and it stays the same document', async t => {
  const { h, run, file } = await start(t);
  writeFileSync(file, 'one\n');
  run('read', 'one.js');
  await h.message();
  run('state', 'one.js');
  assert.deepEqual(await h.message(), ['one\n', false, false, true, 'open one.js']);
  run('edit', 'one.js');
  const edit = await h.next('workspaceEdit');
  assert.deepEqual(edit.changes.map(({ version, original, text }) => [version, original, text]), [[undefined, 'one\n', 'new one\n']]);
  h.send({ type: 'document', path: file, version: 7, text: 'new one\n', active: false, dirty: true, languageId: 'javascript' });
  h.result(edit);
  assert.equal(await h.message(), true);
  run('state', 'one.js');
  assert.deepEqual(await h.message(), ['new one\n', false, true, true, 'change one.js 1']);
  h.send({ type: 'close', path: file });
  run('state', 'one.js');
  assert.deepEqual((await h.message()).slice(1), [true, false, false, 'close one.js']);
  await h.stop();
});

test('the window learns the number of a text, and the text whether it can change', async t => {
  const { h, run, file } = await start(t);
  writeFileSync(file, 'one\n');
  run('read', 'one.js');
  await h.message();
  assert.deepEqual(await h.next('textHeld'), { type: 'textHeld', path: file, version: 1 });
  h.send({ type: 'heldReadonly', path: file, readonly: true });
  run('number', 'one.js');
  assert.deepEqual(await h.message(), [1, true]);
  const shown = { type: 'document', path: file, text: 'one\n', active: false, dirty: false, crlf: false, languageId: 'javascript' };
  run('state', 'one.js');
  await h.message();
  h.send({ ...shown, version: 1, readonly: true });
  assert.deepEqual(await h.next('textHeld'), { type: 'textHeld', path: file });
  run('state', 'one.js');
  assert.deepEqual(await h.message(), ['one\n', false, false, true]);
  h.send({ ...shown, version: 1 });
  run('number', 'one.js');
  assert.deepEqual(await h.message(), [1, false]);
  h.send({ ...shown, version: 2, text: 'two\n' });
  h.send({ type: 'close', path: file });
  run('read', 'one.js');
  assert.equal((await h.message())[2], 3);
  assert.equal((await h.next('textHeld')).version, 3);
  await h.stop();
});

test('two edits at once run in the order of the calls', async t => {
  const { h, run, file } = await start(t);
  const shown = { type: 'document', path: file, active: false, dirty: true, crlf: false, languageId: 'javascript' };
  h.send({ ...shown, version: 1, text: 'one\n' });
  run('twice', 'one.js');
  const first = await h.next('edit');
  assert.equal(first.text, 'a one\n');
  h.send({ ...shown, version: 2, text: 'a one\n' });
  h.result(first);
  // The second one was made for the text before.
  assert.deepEqual(await h.message(), [true, false]);
  await h.stop();
});

test('a document without a tab gets another language and keeps it in an editor', async t => {
  const { h, run, file } = await start(t);
  writeFileSync(file, 'one\n');
  run('read', 'one.js');
  await h.message();
  run('state', 'one.js');
  await h.message();
  run('language', 'one.js');
  assert.equal(await h.message(), 'python');
  h.send({ type: 'document', path: file, text: 'one\n', languageId: 'javascript', active: true, dirty: false, version: 1 });
  assert.equal((await h.next('mode')).languageId, 'python');
  run('state', 'one.js');
  assert.deepEqual(await h.message(), ['one\n', false, false, true, 'close one.js', 'open one.js']);
  await h.stop();
});

test('an editor shows the same document, whatever ends its lines', async t => {
  const { p, h, run } = await start(t);
  const windows = process.platform === 'win32';
  for (const [name, disk, crlf] of [['single.js', 'one', windows], ['mixed.js', 'one\r\ntwo\n', false], ['crlf.js', 'one\r\ntwo\r\n', true]]) {
    const path = join(p.root, name), text = crlf ? disk : disk.replaceAll('\r\n', '\n');
    writeFileSync(path, disk);
    run('read', name);
    assert.equal((await h.message())[0], text);
    h.send({ type: 'document', path, text, crlf, languageId: 'javascript', active: true, dirty: false, version: 1 });
    run('state', name);
    assert.deepEqual(await h.message(), [text, false, false, true, 'open ' + name], name);
  }
  await h.stop();
});
