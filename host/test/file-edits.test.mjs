import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fixture } from './files-window.mjs';

/* global v, memory, log, args */

test('a workspace edit creates, changes, moves and deletes files of a file system of an extension', async t => {
  const { h, run, asked, tabs } = await fixture(t);
  const made = await run(async () => {
    const edit = new v.WorkspaceEdit(), a = v.Uri.parse('mem:/a.txt'), b = v.Uri.parse('mem:/b.txt'), c = v.Uri.parse('mem:/sub/c.txt');
    edit.createFile(a);
    edit.createFile(b, { contents: Buffer.from('second') });
    edit.insert(a, new v.Position(0, 0), 'first');
    edit.renameFile(b, c);
    const done = await v.workspace.applyEdit(edit);
    const text = async uri => (await v.workspace.openTextDocument(uri)).getText();
    return [done, [...memory.entries.keys()], await text(a), await text(c)];
  });
  assert.deepEqual(made.value, [true, ['/', '/a.txt', '/sub', '/sub/c.txt'], 'first', 'second']);
  assert.deepEqual(made.log.filter(line => !line.startsWith('open')),
    ['will create a.txt,b.txt', 'did create a.txt,b.txt', 'will move b.txt>c.txt', 'did move b.txt>c.txt']);
  // The text that is not on the disk yet is in a tab.
  assert.deepEqual([...tabs.values()].map(tab => [tab.uri, tab.background, tab.text]), [['mem:/a.txt', true, 'first']]);
  assert.deepEqual(asked, []);

  // Unsaved text and its tab go along.
  const moved = await run(async () => {
    const edit = new v.WorkspaceEdit(), a = v.Uri.parse('mem:/a.txt'), d = v.Uri.parse('mem:/d.txt');
    edit.insert(a, new v.Position(0, 5), ' text');
    edit.renameFile(a, d);
    edit.insert(d, new v.Position(0, 0), 'my ');
    const done = await v.workspace.applyEdit(edit);
    const docs = v.workspace.textDocuments.filter(doc => /^\/[ad].txt$/.test(doc.uri.path));
    return [done, docs.map(doc => [doc.uri.path, doc.isDirty, doc.getText()])];
  });
  assert.deepEqual(moved.value, [true, [['/d.txt', true, 'my first text']]]);
  assert.deepEqual([...tabs.values()].map(tab => [tab.uri, tab.text]), [['mem:/d.txt', 'my first text']]);

  // Nothing can bring these back, so the user is asked.
  const gone = await run(async () => {
    const edit = new v.WorkspaceEdit();
    edit.deleteFile(v.Uri.parse('mem:/sub'), { recursive: true });
    edit.deleteFile(v.Uri.parse('mem:/d.txt'));
    edit.deleteFile(v.Uri.parse('mem:/none'), { ignoreIfNotExists: true });
    return [await v.workspace.applyEdit(edit), [...memory.entries.keys()]];
  });
  assert.deepEqual(gone.value, [true, ['/']]);
  assert.deepEqual(gone.log, ['will delete sub,d.txt', 'close c.txt', 'close d.txt', 'did delete sub,d.txt']);
  assert.deepEqual(asked, ['Confirm Workspace Edit: Permanently delete mem:/sub · Permanently delete mem:/d.txt with unsaved changes']);
  assert.equal(tabs.size, 0);
  await h.stop();
});

test('the window hears which steps belong to one edit', async t => {
  const { h, p, run, steps } = await fixture(t);
  const dir = join(p.dir, 'steps');
  mkdirSync(dir);
  writeFileSync(join(dir, 'a'), 'a');
  const { value } = await run(async () => {
    const [dir] = args, at = name => v.Uri.file(dir + '/' + name);
    const edit = new v.WorkspaceEdit();
    edit.renameFile(at('a'), at('b'));
    edit.createFile(at('folder'), { folder: true });
    edit.createFile(at('folder/c'));
    edit.deleteFile(at('b'));
    const done = await v.workspace.applyEdit(edit);
    await v.workspace.fs.rename(at('folder'), at('other'));
    const next = new v.WorkspaceEdit();
    next.deleteFile(at('other'), { recursive: true });
    return [done, await v.workspace.applyEdit(next)];
  }, dir);
  assert.deepEqual(value, [true, true]);
  const first = steps[0][1];
  assert.ok(first > 0);
  assert.deepEqual(steps, [['moved', first], ['made', first], ['made', first], ['deleted', first],
    ['moved', undefined], ['deleted', first + 1]]);
  assert.deepEqual(readdirSync(dir), []);
  await h.stop();
});

test('what a listener does is no part of the edit', async t => {
  const { h, p, run, steps } = await fixture(t);
  const dir = join(p.dir, 'steps');
  mkdirSync(dir);
  for (const name of ['a', 'b', 'c']) writeFileSync(join(dir, name), name);
  const { value } = await run(async () => {
    const [dir] = args, at = name => v.Uri.file(dir + '/' + name), move = name => v.workspace.fs.rename(at(name), at(name + '1'));
    const later = Promise.withResolvers();
    const listeners = [
      v.workspace.onWillCreateFiles(e => e.waitUntil(move('a'))),
      v.workspace.onDidCreateFiles(() => { move('b').then(() => setTimeout(() => move('c').then(later.resolve), 50)); }),
    ];
    const edit = new v.WorkspaceEdit();
    edit.createFile(at('folder'), { folder: true });
    const done = await v.workspace.applyEdit(edit);
    await later.promise;
    for (const listener of listeners) listener.dispose();
    return done;
  }, dir);
  assert.equal(value, true);
  assert.deepEqual(steps.map(([kind, group]) => [kind, group > 0]), [['moved', false], ['made', true], ['moved', false], ['moved', false]]);
  await h.stop();
});

test('without an answer a workspace edit leaves a file system alone', async t => {
  const { h, run, asked, answers } = await fixture(t);
  answers.confirm = 0;
  const { value } = await run(async () => {
    memory.entries.set('/a', Buffer.from('a')).set('/b', Buffer.from('b'));
    const apply = async change => { const edit = new v.WorkspaceEdit(); change(edit); return v.workspace.applyEdit(edit); };
    const a = v.Uri.parse('mem:/a'), b = v.Uri.parse('mem:/b');
    return [
      await apply(edit => edit.deleteFile(a)), await apply(edit => edit.renameFile(a, b, { overwrite: true })),
      await apply(edit => edit.renameFile(a, b)), await apply(edit => edit.renameFile(a, b, { ignoreIfExists: true })),
      await apply(edit => edit.deleteFile(v.Uri.parse('mem:/none'))), [...memory.entries.values()].map(String),
    ];
  });
  assert.deepEqual(value, [false, false, false, true, false, ['null', 'a', 'b']]);
  assert.deepEqual(asked, ['Confirm Workspace Edit: Permanently delete mem:/a', 'Confirm Workspace Edit: Replace mem:/b']);
  await h.stop();
});

test('unsaved text stays if nobody agreed to lose it', async t => {
  const { h, run, asked, tabs, answers } = await fixture(t);
  const { value } = await run(async () => {
    memory.entries.set('/a', Buffer.from('a'));
    const a = v.Uri.parse('mem:/a'), edit = new v.WorkspaceEdit();
    edit.insert(a, new v.Position(0, 0), 'my ');
    return v.workspace.applyEdit(edit);
  });
  assert.equal(value, true);
  const remove = () => run(async () => {
    const edit = new v.WorkspaceEdit();
    edit.deleteFile(v.Uri.parse('mem:/a'), undefined, { needsConfirmation: true, label: 'Cleanup' });
    return v.workspace.applyEdit(edit);
  });
  answers.confirm = 0;
  assert.equal((await remove()).value, false);
  assert.deepEqual(asked, ['Refactor Preview: Cleanup', 'Confirm Workspace Edit: Permanently delete mem:/a with unsaved changes']);
  // Neither the refused edit nor the extension itself closes the tab.
  await run(async () => v.workspace.fs.delete(v.Uri.parse('mem:/a')));
  assert.deepEqual([...tabs.values()].map(tab => tab.text), ['my a']);
  await h.stop();
});

test('listeners add changes of every kind to an operation, and hear of it once', async t => {
  const { h, p, run, asked } = await fixture(t);
  const { value, log } = await run(async () => {
    const memo = v.Uri.parse('mem:/memo.txt'), extra = v.Uri.parse('mem:/extra.txt');
    memory.entries.set('/memo.txt', Buffer.from('memo'));
    const listener = v.workspace.onWillCreateFiles(e => {
      if (e.files[0].path.endsWith('extra.txt')) return;
      const edit = new v.WorkspaceEdit();
      edit.insert(memo, new v.Position(0, 0), 'my ');
      edit.createFile(extra);
      e.waitUntil(Promise.resolve(edit));
    });
    const edit = new v.WorkspaceEdit();
    edit.createFile(v.Uri.parse('mem:/one.txt'));
    edit.createFile(v.Uri.parse('mem:/two.txt'));
    const done = await v.workspace.applyEdit(edit);
    listener.dispose();
    return [done, [...memory.entries.keys()], (await v.workspace.openTextDocument(memo)).getText()];
  });
  assert.deepEqual(value, [true, ['/', '/memo.txt', '/extra.txt', '/one.txt', '/two.txt'], 'my memo']);
  assert.deepEqual(log.filter(line => !line.startsWith('open')),
    ['will create one.txt,two.txt', 'will create extra.txt', 'did create extra.txt', 'did create one.txt,two.txt']);
  assert.deepEqual(asked, ['Review File Changes: Proposed edits · memo.txt, extra.txt']);

  // The same for a file of the user.
  h.send({ type: 'prepareFileOperation', session: 5, operation: 'delete', path: p.path });
  assert.deepEqual((await h.next('fileOperationReady')).changes, []);
  await h.stop();
});

test('files of a provider are formatted before they are saved, and slow listeners can be left out', async t => {
  const { h, p, run } = await fixture(t);
  const { value } = await run(async () => {
    const a = v.Uri.parse('mem:/a.txt');
    memory.entries.set('/a.txt', Buffer.from('a'));
    const config = v.workspace.getConfiguration();
    await config.update('editor.formatOnSave', true, true);
    await config.update('editor.codeActionsOnSave', { 'source.fixAll': 'explicit' }, true);
    const start = new v.Position(0, 0), all = { scheme: 'mem' };
    v.languages.registerDocumentFormattingEditProvider(all, {
      provideDocumentFormattingEdits: () => [v.TextEdit.insert(start, 'formatted ')],
    });
    v.languages.registerCodeActionsProvider(all, {
      provideCodeActions(doc) {
        const action = new v.CodeAction('Fix', v.CodeActionKind.SourceFixAll);
        action.edit = new v.WorkspaceEdit();
        action.edit.insert(doc.uri, start, 'fixed ');
        return [action];
      },
    }, { providedCodeActionKinds: [v.CodeActionKind.SourceFixAll] });
    const doc = await v.workspace.openTextDocument(a);
    const editor = await v.window.showTextDocument(doc);
    await editor.edit(edit => edit.insert(start, 'my '));
    return [await doc.save(), memory.entries.get('/a.txt').toString()];
  });
  assert.deepEqual(value, [true, 'formatted fixed my a']);

  // A listener that never ends holds nothing up for long.
  await run(async () => {
    await v.workspace.getConfiguration().update('files.participants.timeout', 300, true);
    v.workspace.onWillDeleteFiles(e => e.waitUntil(new Promise(() => {})));
  });
  h.send({ type: 'prepareFileOperation', session: 5, operation: 'delete', path: p.path });
  const shown = await h.next('progress');
  assert.deepEqual([shown.title, shown.cancellable, shown.done], ["Running 'File Delete' participants...", true, false]);
  assert.deepEqual((await h.next('progress')).done, true);
  assert.deepEqual((await h.next('fileOperationReady')).changes, []);
  await run(async () => v.workspace.getConfiguration().update('files.participants.timeout', 8000, true));
  h.send({ type: 'prepareFileOperation', session: 6, operation: 'delete', path: p.path });
  h.send({ type: 'cancelProgress', id: (await h.next('progress')).id });
  assert.equal((await h.next('progress')).done, true);
  assert.deepEqual((await h.next('fileOperationReady')).changes, []);
  await h.stop();
});

test('folders and files outside of the workspace move, copy and go to the Recycle Bin', async t => {
  const { h, p, run, asked } = await fixture(t);
  const outside = join(p.dir, 'outside');
  mkdirSync(join(outside, 'deep'), { recursive: true });
  mkdirSync(join(p.root, 'folder'));
  writeFileSync(join(outside, 'deep', 'a.txt'), 'a');
  writeFileSync(join(p.root, 'folder', 'b.txt'), 'b');
  const { value, log } = await run(async () => {
    const [root, outside] = args.map(path => v.Uri.file(path)), at = v.Uri.joinPath;
    const edit = new v.WorkspaceEdit();
    edit.renameFile(at(outside, 'deep'), at(outside, 'moved'));
    edit.createFile(at(outside, 'new.txt'), { contents: Buffer.from('new') });
    edit.deleteFile(at(root, 'folder'), { recursive: true });
    const done = await v.workspace.applyEdit(edit);
    await v.workspace.fs.copy(at(outside, 'moved'), at(root, 'copied'));
    await v.workspace.fs.rename(at(outside, 'new.txt'), at(root, 'copied', 'a.txt'), { overwrite: true });
    await v.workspace.fs.delete(at(outside, 'moved'), { recursive: true, useTrash: true });
    return done;
  }, p.root, outside);
  assert.equal(value, true);
  assert.deepEqual(readdirSync(outside), []);
  assert.equal(readFileSync(join(p.root, 'copied', 'a.txt'), 'utf8'), 'new');
  assert.equal(existsSync(join(p.root, 'folder')), false);
  assert.deepEqual(asked, ['bin project/folder', 'bin project/copied/a.txt', 'bin outside/moved']);
  // Operations of workspace.fs have no events in VS Code.
  assert.deepEqual(log, ['will move deep>moved', 'did move deep>moved', 'will create new.txt', 'did create new.txt',
    'will delete folder', 'did delete folder']);
  await h.stop();
});

test('without the Recycle Bin a file goes for good, which the window asks about', async t => {
  const { h, p, run, asked } = await fixture(t);
  writeFileSync(join(p.root, 'other.txt'), '');
  const remove = async options => (await run(async () => {
    const edit = new v.WorkspaceEdit();
    edit.deleteFile(v.Uri.file(args[0]), args[1]);
    return v.workspace.applyEdit(edit);
  }, options.path, options)).value;
  assert.equal(await remove({ path: join(p.root, 'other.txt'), skipTrashBin: true }), true);
  assert.deepEqual(asked, ['for good project/other.txt']);
  await h.stop();
});

test('each content provider of a scheme is asked, the newest one first', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    const provide = text => v.workspace.registerTextDocumentContentProvider('words', {
      provideTextDocumentContent: uri => uri.path.includes(text) ? text : undefined,
    });
    const all = [provide('one'), provide('two'), provide('o')];
    const open = async path => {
      try { return (await v.workspace.openTextDocument(v.Uri.parse('words:' + path))).getText(); } catch { return 'error'; }
    };
    return [await open('one'), await open('two'), await open('t'), await open('x')];
  });
  assert.deepEqual(value, ['o', 'o', 'error', 'error']);
  await h.stop();
});

test('a file system that ignores case has one document for all spellings', async t => {
  const { h, run } = await fixture(t);
  const { value } = await run(async () => {
    memory.entries.set('/Case.txt', Buffer.from('x'));
    const first = await v.workspace.openTextDocument(v.Uri.parse('mem:/Case.txt'));
    return (await v.workspace.openTextDocument(v.Uri.parse('mem:/case.txt'))) === first;
  });
  assert.equal(value, true);
  await h.stop();
});
