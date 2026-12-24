import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

// Each scheme gets its own extension. Its first workspace.fs call has
// to cross the RPC boundary and trigger onFileSystem before it can run.
async function fixture(t, ...schemes) {
  const p = project(t);
  function extension(name, event, source) {
    const root = join(p.dir, name);
    mkdirSync(root);
    writeFileSync(join(root, 'package.json'), JSON.stringify({
      name, publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' },
      main: './extension.js', activationEvents: [event],
    }));
    writeFileSync(join(root, 'extension.js'), source);
    return root;
  }
  const client = extension('consumer', 'onCommand:test.fs', `
    const v = require('vscode');
    exports.activate = context => context.subscriptions.push(v.commands.registerCommand('test.fs', async (method, ...args) => {
      let reply;
      try {
        const params = args.map(a => typeof a === 'string' ? v.Uri.parse(a) : Array.isArray(a) ? Uint8Array.from(a) : a);
        const value = await v.workspace.fs[method](...params);
        reply = value instanceof Uint8Array ? [...value] : value ?? true;
      } catch (error) {
        reply = error instanceof v.FileSystemError ? error.code : error.message;
      }
      await v.window.showInformationMessage(JSON.stringify(reply));
    }));
  `);
  const providers = schemes.map(name => extension(name, 'onFileSystem:' + name, `
    const { workspace, EventEmitter, FileType, FilePermission, FileSystemError } = require('vscode');
    exports.activate = context => {
      const scheme = context.extension.packageJSON.name;
      const emitter = new EventEmitter();
      const entries = new Map([['/', null], ['/one', Buffer.from([0, 1, 255])], ['/two', Buffer.from([2])], ['/locked', Buffer.from([3])]]);
      function read(uri) {
        if (!entries.has(uri.path)) throw FileSystemError.FileNotFound(uri);
        return entries.get(uri.path);
      }
      const provider = {
        onDidChangeFile: emitter.event, watch() {},
        stat(uri) {
          const entry = read(uri);
          return { type: entry ? FileType.File : FileType.Directory, ctime: 1, mtime: 2, size: entry?.length ?? 0,
            permissions: uri.path === '/locked' ? FilePermission.Readonly : undefined };
        },
        readDirectory(uri) {
          return [...entries].filter(([path]) => path !== '/' && require('node:path').posix.dirname(path) === uri.path)
            .map(([path, data]) => [require('node:path').posix.basename(path), data ? FileType.File : FileType.Directory]);
        },
        createDirectory(uri) { entries.set(uri.path, null); },
        readFile: read,
        writeFile(uri, data, options) {
          if (!options.create || !entries.has(require('node:path').posix.dirname(uri.path))) throw new Error('Missing parent');
          if (!options.overwrite && entries.has(uri.path)) throw FileSystemError.FileExists(uri);
          entries.set(uri.path, data);
        },
        delete(uri) { entries.delete(uri.path); },
        rename(from, to, options) {
          this.writeFile(to, read(from), { create: true, overwrite: options.overwrite });
          entries.delete(from.path);
        },
        copy(from, to, options) {
          if (to.path === '/two') throw FileSystemError.Unavailable(to);
          this.writeFile(to, read(from), { create: true, overwrite: options.overwrite });
        },
      };
      if (scheme === 'basic') delete provider.copy;
      const registration = workspace.registerFileSystemProvider(scheme, provider, { isReadonly: scheme === 'readonly' });
      context.subscriptions.push(emitter, registration);
    };
  `));
  const h = await launch(t, p, client, ...providers);
  const send = (...args) => h.send({ type: 'command', id: 'test.fs', args });
  return { h, p, send, async run(...args) { send(...args); return h.message(); } };
}

test('lazy filesystem providers serve stat, listings, bytes, recursive mkdir, writes, deletes and typed failures', async t => {
  const { h, run } = await fixture(t, 'meta', 'dir', 'read', 'write', 'mkdir', 'remove', 'missing', 'invalid');
  assert.deepEqual(await run('stat', 'meta:/one'), { type: 1, ctime: 1, mtime: 2, size: 3 });
  assert.deepEqual(await run('readDirectory', 'dir:/'), [['one', 1], ['two', 1], ['locked', 1]]);
  assert.deepEqual(await run('readFile', 'read:/one'), [0, 1, 255]);
  assert.equal(await run('writeFile', 'write:/nested/folder/file', [0, 255, 3]), true);
  assert.deepEqual(await run('readFile', 'write:/nested/folder/file'), [0, 255, 3]);
  assert.equal(await run('createDirectory', 'mkdir:/nested/sub'), true);
  assert.deepEqual(await run('readDirectory', 'mkdir:/nested'), [['sub', 2]]);
  assert.equal(await run('delete', 'remove:/one'), true);
  assert.equal(await run('stat', 'remove:/one'), 'FileNotFound');
  assert.equal(await run('stat', 'missing:/absent'), 'FileNotFound');
  assert.equal(await run('readDirectory', 'invalid:/one'), 'FileNotADirectory');
  assert.equal(await run('stat', 'noprovider:/missing'), 'Unavailable');
  await h.stop();
});

test('provider transfer uses one handle, preserves targets on error and supports byte-copy fallback', async t => {
  const { h, run } = await fixture(t, 'move', 'clone', 'basic');
  assert.equal(await run('rename', 'move:/one', 'move:/folder/destination'), true);
  assert.deepEqual(await run('readFile', 'move:/folder/destination'), [0, 1, 255]);
  assert.equal(await run('readFile', 'move:/one'), 'FileNotFound');
  for (const name of ['clone', 'basic']) {
    assert.equal(await run('copy', name + ':/one', name + ':/dir/file'), true);
    assert.deepEqual(await run('readFile', name + ':/dir/file'), [0, 1, 255]);
    assert.equal(await run('copy', name + ':/one', name + ':/two'), 'FileExists');
  }
  assert.equal(await run('copy', 'clone:/one', 'clone:/two', { overwrite: true }), 'Unavailable');
  assert.deepEqual(await run('readFile', 'clone:/two'), [2]);
  assert.equal(await run('copy', 'basic:/one', 'basic:/two', { overwrite: true }), true);
  assert.deepEqual(await run('readFile', 'basic:/two'), [0, 1, 255]);
  await h.stop();
});

test('provider mutations respect read-only registration, file permissions, Trash and files that are there', async t => {
  const { h, p, run } = await fixture(t, 'readonly', 'locked');
  for (const args of [['writeFile', 'readonly:/one', [4]], ['createDirectory', 'readonly:/new'], ['delete', 'readonly:/one'],
    ['rename', 'readonly:/one', 'readonly:/new'], ['copy', 'readonly:/one', 'readonly:/new'],
    ['copy', 'locked:/one', 'locked:/locked', { overwrite: true }], ['copy', 'locked:/one', 'readonly:/new']]) {
    assert.equal(await run(...args), 'NoPermissions', JSON.stringify(args));
  }
  assert.equal(await run('rename', fileUri(p.path), 'locked:/one'), 'FileExists');
  assert.equal(await run('copy', 'locked:/one', fileUri(p.path)), 'FileExists');
  assert.equal(await run('delete', 'locked:/one', { useTrash: true }), 'Unknown');
  assert.equal(await run('delete', 'locked:/one', { useTrash: 'true' }), 'Unknown');
  assert.deepEqual(await run('readFile', 'locked:/one'), [0, 1, 255]);
  assert.deepEqual(await run('readFile', 'readonly:/one'), [0, 1, 255]);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  await h.stop();
});

test('files go from one file system to another', async t => {
  const { h, p, run } = await fixture(t, 'here', 'there');
  assert.equal(await run('copy', 'here:/one', 'there:/folder/new'), true);
  assert.deepEqual(await run('readFile', 'there:/folder/new'), [0, 1, 255]);
  assert.equal(await run('rename', 'here:/two', 'there:/one', { overwrite: true }), true);
  assert.deepEqual([await run('readFile', 'here:/two'), await run('readFile', 'there:/one')], ['FileNotFound', [2]]);
  const file = join(p.root, 'new', 'file');
  assert.equal(await run('copy', 'here:/one', fileUri(file)), true);
  assert.deepEqual([...readFileSync(file)], [0, 1, 255]);
  await h.stop();
});

test('local copies come from the disk, and the window moves and deletes files', async t => {
  const { h, p, send, run } = await fixture(t);
  const from = fileUri(p.path), to = join(p.root, 'copy.js');
  h.send({ type: 'document', path: p.path, text: 'unsaved', languageId: 'javascript', version: 4, dirty: true, active: true });
  send('copy', from, fileUri(to));
  assert.equal(await h.message(), true);
  assert.equal(readFileSync(to, 'utf8'), 'source');
  const other = join(p.root, 'other.js');
  send('rename', from, fileUri(other));
  const move = await h.next('moveFile');
  assert.deepEqual([move.path, move.newPath], [p.path, other]);
  h.result(move, 'No.', false);
  assert.equal(await h.message(), 'NoPermissions');
  assert.equal(await run('rename', from, fileUri(to)), 'FileExists');
  assert.equal(await run('rename', fileUri(other), fileUri(join(p.root, 'new.js'))), 'FileNotFound');
  assert.equal(await run('copy', from, fileUri(join(p.dir, 'outside'))), true);
  assert.equal(readFileSync(join(p.dir, 'outside'), 'utf8'), 'source');
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  await h.stop();
});

test('what is deleted or replaced goes to the Recycle Bin first', async t => {
  const { h, p, run, send } = await fixture(t);
  const source = fileUri(p.path), target = join(p.root, 'keep.js');
  writeFileSync(target, 'keep');
  assert.equal(await run('copy', source, fileUri(target)), 'FileExists');
  for (const args of [['copy', source, fileUri(target), { overwrite: true }],
    ['rename', source, fileUri(target), { overwrite: true }], ['delete', source, { useTrash: true }]]) {
    send(...args);
    const request = await h.next('discardFile');
    assert.deepEqual([request.path, request.trash], [args[0] === 'delete' ? p.path : target, true]);
    h.result(request, 'Canceled', false);
    assert.equal(await h.message(), 'NoPermissions');
  }
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  assert.equal(readFileSync(target, 'utf8'), 'keep');
  await h.stop();
});
