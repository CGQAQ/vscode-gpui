import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { launch, project } from './helpers.mjs';

function extension(p, activate, manifest = {}) {
  const name = manifest.name ?? 'provider-lifecycle';
  const root = join(p.dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    publisher: 'local', name, version: '1.0.0', engines: { vscode: '^1.150.0' },
    main: 'extension.cjs', activationEvents: ['*'], ...manifest,
  }));
  writeFileSync(join(root, 'extension.cjs'), "const v = require('vscode');\n" +
    "const report = value => v.window.showInformationMessage(JSON.stringify(value));\n" +
    'exports.activate = ' + activate.toString());
  return root;
}

function fixture(t, p, activate, contributes = {}) {
  return launch(t, p, extension(p, activate, { contributes }));
}

test('replacing a text content provider uses the new registration for fresh URIs', async t => {
  const h = await fixture(t, project(t), function activate(context) {
    const register = value => v.workspace.registerTextDocumentContentProvider('sample', {
      provideTextDocumentContent: () => value,
    });
    context.subscriptions.push(v.commands.registerCommand('sample.replace', async () => {
      const first = register('old');
      const old = await v.workspace.openTextDocument(v.Uri.parse('sample:/first'));
      first.dispose();
      context.subscriptions.push(register('new'));
      const current = await v.workspace.openTextDocument(v.Uri.parse('sample:/second'));
      report([old.getText(), current.getText()]);
    }));
  }, { commands: [{ command: 'sample.replace', title: 'Replace Content Provider' }] });
  h.command('sample.replace');
  assert.deepEqual(await h.message(), ['old', 'new']);
  await h.stop();
});

test('a content-only custom document change invalidates old undo callbacks and saves the new model', async t => {
  const p = project(t);
  const path = join(p.root, 'sample.raw');
  writeFileSync(path, Buffer.from([0]));
  const h = await fixture(t, p, function activate(context) {
    const changes = new v.EventEmitter();
    context.subscriptions.push(changes, v.window.registerCustomEditorProvider('sample.raw', {
      onDidChangeCustomDocument: changes.event,
      openCustomDocument(uri) { return { uri, byte: 0, dispose() {} }; },
      resolveCustomEditor(document, panel) {
        panel.webview.onDidReceiveMessage(byte => {
          document.byte = byte;
          if (byte === 1) changes.fire({ document, undo() { document.byte = 0; }, redo() { document.byte = 1; } });
          else changes.fire({ document });
        });
        panel.webview.html = '<p>Raw data</p>';
      },
      saveCustomDocument(document) { return v.workspace.fs.writeFile(document.uri, Uint8Array.of(document.byte)); },
    }));
  }, { customEditors: [{ viewType: 'sample.raw', displayName: 'Raw', selector: [{ filenamePattern: '*.raw' }] }] });
  h.send({ type: 'openEditor', path, viewType: 'sample.raw' });
  const { id } = await h.next('panel');
  for (const byte of [1, 2]) {
    h.send({ type: 'webviewMessage', id, message: byte });
    const state = await h.next('customState');
    assert.deepEqual([state.revision, state.dirty], [byte, true]);
  }
  h.send({ type: 'customAction', id, action: 'undo' });
  h.send({ type: 'customAction', id, action: 'save', close: true });
  const saved = await h.next('customState');
  assert.deepEqual([saved.revision, saved.dirty, saved.close], [2, false, true]);
  assert.deepEqual([...readFileSync(path)], [2]);
  h.send({ type: 'dispose', id });
  await h.stop();
});

test('a relative pattern watches files outside the workspace and stops on disposal', async t => {
  const p = project(t);
  const outside = join(p.dir, 'external');
  mkdirSync(outside);
  const h = await fixture(t, p, function activate(context) {
    const folder = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, '..', 'external');
    const watcher = v.workspace.createFileSystemWatcher(new v.RelativePattern(folder, '**/*.txt'));
    context.subscriptions.push(watcher, watcher.onDidCreate(uri => {
      watcher.dispose();
      report(uri.fsPath);
    }));
    report('ready');
  });
  assert.equal(await h.message(), 'ready');
  // Allow the initial directory scan on systems without fs.watch.
  await delay(100);
  writeFileSync(join(outside, 'ignored.md'), 'ignored');
  writeFileSync(join(outside, 'included.txt'), 'included');
  assert.equal(await h.message(), join(outside, 'included.txt'));
  await h.stop();
});

test('virtual watches route only matching URIs, survive provider replacement and release subscriptions', async t => {
  const h = await fixture(t, project(t), function activate(context) {
    const changes = new v.EventEmitter();
    const base = v.Uri.parse('fileset://repo/root');
    const register = name => v.workspace.registerFileSystemProvider('fileset', {
      onDidChangeFile: changes.event,
      watch(uri, options) {
        report([name, uri.toString(), options.recursive]);
        return new v.Disposable(() => report([name, 'released']));
      },
      stat() {}, readDirectory() {}, readFile() {}, writeFile() {}, createDirectory() {}, delete() {}, rename() {},
    }, { isCaseSensitive: true });
    const watcher = v.workspace.createFileSystemWatcher(new v.RelativePattern(base, '**/*.txt'));
    let registration = register('first');
    context.subscriptions.push(changes, watcher, registration,
      watcher.onDidCreate(uri => report(['created', uri.toString()])),
      watcher.onDidChange(uri => report(['changed', uri.toString()])),
      watcher.onDidDelete(uri => report(['deleted', uri.toString()])),
      v.commands.registerCommand('sample.replace', () => {
        registration.dispose();
        registration = register('second');
        context.subscriptions.push(registration);
      }),
      v.commands.registerCommand('sample.release', () => watcher.dispose()),
      v.commands.registerCommand('sample.emit', () => {
        const uri = v.Uri.joinPath(base, 'child/a.txt');
        changes.fire([
          { type: v.FileChangeType.Created, uri: uri.with({ authority: 'elsewhere' }) },
          { type: v.FileChangeType.Created, uri: uri.with({ path: '/ROOT/a.txt' }) },
          { type: v.FileChangeType.Created, uri: v.Uri.joinPath(base, 'ignored.md') },
          { type: v.FileChangeType.Created, uri },
          { type: v.FileChangeType.Changed, uri },
          { type: v.FileChangeType.Deleted, uri },
        ]);
      }));
  });
  for (const name of ['first', 'second']) {
    assert.deepEqual(await h.message(), [name, 'fileset://repo/root', true]);
    h.command('sample.emit');
    const batch = [await h.message(), await h.message(), await h.message()];
    assert.deepEqual(batch.sort(), ['changed', 'created', 'deleted'].map(type => [type, 'fileset://repo/root/child/a.txt']));
    h.command(name === 'first' ? 'sample.replace' : 'sample.release');
    assert.deepEqual(await h.message(), [name, 'released']);
  }
  await h.stop();
});

test('fsChunks handles short reads and writes and closes descriptors even on provider failure', async t => {
  const p = project(t);
  const provider = extension(p, function activate(context) {
    const changes = new v.EventEmitter();
    let data, reads = 0, writes = 0, closed = 0;
    context.subscriptions.push(changes, v.workspace.registerFileSystemProvider('chunked', {
      onDidChangeFile: changes.event,
      watch() { return new v.Disposable(() => {}); },
      stat(uri) {
        if (uri.path === '/') return { type: v.FileType.Directory, ctime: 1, mtime: 1, size: 0 };
        if (!data) throw v.FileSystemError.FileNotFound(uri);
        return { type: v.FileType.File, ctime: 1, mtime: 1, size: data.length };
      },
      open(uri, { create }) {
        if (uri.path === '/fail') return 2;
        if (create) { data = Buffer.alloc(0); return 0; }
        return 1;
      },
      write(fd, pos, buf, offset, length) {
        if (fd !== 0 || pos !== data.length || length > 65536) throw new Error('Invalid write');
        const n = Math.min(32768, length);
        data = Buffer.concat([data, buf.subarray(offset, offset + n)]);
        writes++;
        return n;
      },
      read(fd, pos, buf, offset, length) {
        if (fd === 2) throw v.FileSystemError.Unavailable('Read failed');
        if (fd !== 1 || length > 65536) throw new Error('Invalid read');
        reads++;
        return data.copy(buf, offset, pos, pos + Math.min(length, 32768));
      },
      close() { closed++; },
      readDirectory() {}, createDirectory() {}, delete() {}, rename() {},
      readFile() { throw new Error('Unexpected whole-file read'); },
      writeFile() { throw new Error('Unexpected whole-file write'); },
    }));
    return { counts: () => [writes, reads, closed] };
  }, { name: 'chunked', enabledApiProposals: ['fsChunks'], activationEvents: ['onFileSystem:chunked'] });
  // The first workspace.fs request for a lazy scheme goes through the
  // workbench. Later calls can use the extension host's in-process shortcut.
  const writer = extension(p, function activate(context) {
    context.subscriptions.push(v.commands.registerCommand('sample.write', async () => {
      const uri = v.Uri.parse('chunked:/text');
      const expected = 'a'.repeat(65535) + '🌐';
      await v.workspace.fs.writeFile(uri, Buffer.from(expected));
      const value = await v.workspace.openTextDocument(uri);
      let failed = false;
      try { await v.workspace.openTextDocument(v.Uri.parse('chunked:/fail')); } catch { failed = true; }
      const counts = v.extensions.getExtension('local.chunked').exports.counts();
      report([value.getText() === expected, failed, counts]);
    }));
  }, { name: 'writer', activationEvents: ['onCommand:sample.write'] });
  const h = await launch(t, p, writer, provider);
  h.command('sample.write');
  assert.deepEqual(await h.message(), [true, true, [3, 4, 3]]);
  await h.stop();
});
