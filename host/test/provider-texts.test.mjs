import assert from 'node:assert/strict';
import { join } from 'node:path';
import test from 'node:test';
import { fixture } from './files-window.mjs';
/* global v, memory, log, args */

test('files of extensions open in other encodings, and are saved in them', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    const uri = v.Uri.parse('mem:/latin.txt'), bytes = Buffer.from('Hell\u00f6\n', 'latin1');
    memory.entries.set('/latin.txt', bytes);
    const doc = await v.workspace.openTextDocument(uri, { encoding: 'cp1252' });
    const first = [doc.encoding, doc.getText()];
    const insert = async text => {
      const edit = new v.WorkspaceEdit();
      edit.insert(uri, new v.Position(0, 0), text);
      return [await v.workspace.applyEdit(edit), await doc.save()];
    };
    const saved = [await insert('\u00dc'), [...memory.entries.get('/latin.txt')]];
    // A character that the encoding doesn't have stays in the editor.
    const lost = [await insert('\u4e2d'), doc.isDirty, memory.entries.get('/latin.txt').length];
    const error = await v.workspace.openTextDocument(uri, { encoding: 'utf16le' }).then(() => null, error => error.message);
    return [first, saved, lost, error];
  });
  assert.deepEqual(value, [['cp1252', 'Hell\u00f6\n'], [[true, true], [...Buffer.from('\u00dcHell\u00f6\n', 'latin1')]],
    [[true, false], true, 7], 'Cannot re-open a dirty text document with different encoding. Save it first.']);
  await h.stop();
});

test('an open file changes its encoding, with an event, and so does a new text', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    const uri = v.Uri.parse('mem:/wide.txt');
    memory.entries.set('/wide.txt', Buffer.from('a\0b\0'));
    const doc = await v.workspace.openTextDocument(uri, { encoding: 'utf16le' });
    let changes = 0;
    v.workspace.onDidChangeTextDocument(e => { if (e.document === doc) changes++; });
    const first = doc.getText();
    memory.entries.set('/wide.txt', Buffer.from('ab'));
    await v.workspace.openTextDocument(uri, { encoding: 'windows1252' });
    const draft = await v.workspace.openTextDocument({ content: 'new' });
    await v.workspace.openTextDocument(draft.uri, { encoding: 'windows1252' });
    return [first, doc.getText(), doc.encoding, changes > 0, draft.encoding];
  });
  assert.deepEqual(value, ['ab', 'ab', 'windows1252', true, 'windows1252']);
  await h.stop();
});

test('most lines decide about the line ends of a text', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    const ends = [];
    for (const [name, text] of [['a', 'a\nb\nc\r\nd'], ['b', 'a\r\nb\r\nc\nd'], ['c', 'a\r\nb']]) {
      memory.entries.set('/' + name, Buffer.from(text));
      const doc = await v.workspace.openTextDocument(v.Uri.parse('mem:/' + name));
      ends.push([doc.eol, doc.getText()]);
    }
    return ends;
  });
  assert.deepEqual(value, [[1, 'a\nb\nc\nd'], [2, 'a\r\nb\r\nc\r\nd'], [2, 'a\r\nb']]);
  await h.stop();
});

test('saving a file without changes writes it again, but not for TextDocument.save', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    const uri = v.Uri.parse('mem:/a'), saved = [];
    memory.entries.set('/a', Buffer.from('a'));
    v.workspace.onDidSaveTextDocument(doc => saved.push(doc.uri.path));
    const doc = await v.workspace.openTextDocument(uri);
    await v.window.showTextDocument(doc);
    const quiet = [await doc.save(), saved.length];
    return [quiet, (await v.workspace.save(uri)).toString(), saved];
  });
  assert.deepEqual(value, [[true, 0], 'mem:/a', ['/a']]);
  await h.stop();
});

test('the command saves a file of an extension that has no changes', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    const uri = v.Uri.parse('mem:/a');
    memory.entries.set('/a', Buffer.from('a'));
    let saved = 0;
    v.workspace.onDidSaveTextDocument(() => saved++);
    const doc = await v.workspace.openTextDocument(uri);
    await v.window.showTextDocument(doc);
    await doc.save();
    const before = saved;
    await v.commands.executeCommand('workbench.action.files.save');
    return [before, saved];
  });
  assert.deepEqual(value, [0, 1]);
  await h.stop();
});

test('listeners change a file of an extension before it is saved', async t => {
  const { h, run, tabs } = await fixture(t);
  const { value } = await run(async () => {
    const uri = v.Uri.parse('mem:/a');
    memory.entries.set('/a', Buffer.from('a\r\nb'));
    const reasons = [];
    v.workspace.onWillSaveTextDocument(e => {
      reasons.push(e.reason);
      e.waitUntil(Promise.resolve([v.TextEdit.setEndOfLine(v.EndOfLine.LF), v.TextEdit.insert(new v.Position(0, 0), 'x')]));
    });
    const edit = new v.WorkspaceEdit();
    edit.insert(uri, new v.Position(0, 1), '!');
    await v.workspace.applyEdit(edit);
    const doc = await v.workspace.openTextDocument(uri);
    return [await doc.save(), reasons, doc.isDirty, doc.eol, String(memory.entries.get('/a'))];
  });
  assert.deepEqual(value, [true, [1], false, 1, 'xa!\nb']);
  assert.equal(tabs.get('mem:/a').dirty, false);
  await h.stop();
});

test('a new text with a path is saved there, and Save As asks', async t => {
  const { h, p, run, saved } = await fixture(t);
  const path = join(p.root, 'new.txt');
  await run(async () => {
    const doc = await v.workspace.openTextDocument(v.Uri.parse('untitled:' + args[0]));
    await v.window.showTextDocument(doc);
    await doc.save();
    await v.workspace.saveAs(doc.uri);
  }, path);
  assert.deepEqual(saved.map(target => target.path?.toLowerCase()), [path.toLowerCase(), undefined]);
  await h.stop();
});

test('places outside of a text are its ends', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    const uri = v.Uri.parse('mem:/a'), at = (line, character) => new v.Position(line, character);
    memory.entries.set('/a', Buffer.from('one\n\u{1f600}'));
    const edit = new v.WorkspaceEdit();
    edit.insert(uri, at(0, 99), '!');
    edit.replace(uri, new v.Range(at(1, 1), at(7, 0)), 'two');
    return [await v.workspace.applyEdit(edit), (await v.workspace.openTextDocument(uri)).getText()];
  });
  assert.deepEqual(value, [true, 'one!\ntwo']);
  await h.stop();
});
