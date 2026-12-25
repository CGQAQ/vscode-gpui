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
    main: './extension.cjs', activationEvents: ['onCommand:test.openEncoded'],
    contributes: { commands: [{ command: 'test.encoding', title: 'Encoding' }] },
  }));
  writeFileSync(join(fixture, 'extension.cjs'), `
    const v = require('vscode');
    exports.activate = () => {
      const changes = [];
      v.workspace.onDidChangeTextDocument(e => changes.push(e.document.encoding));
      v.commands.registerCommand('test.openEncoded', async (file, encodings, useString) => {
        const previous = v.workspace.textDocuments.find(d => d.fileName === file);
        const input = useString ? file : v.Uri.file(file);
        const summarize = doc => ({
          text: doc.getText(), encoding: doc.encoding, version: doc.version, dirty: doc.isDirty, eol: doc.eol,
          same: previous === doc, active: v.window.activeTextEditor?.document.fileName,
        });
        let result;
        try {
          const documents = await Promise.all(encodings.map(encoding =>
            v.workspace.openTextDocument(input, encoding === null ? undefined : { encoding })));
          const doc = documents[0];
          result = { ...summarize(doc), sameInstance: documents.every(d => d === doc), changes: changes.splice(0) };
        } catch (error) {
          result = { error: error.message, previous: previous && summarize(previous) };
        }
        return v.window.showInformationMessage(JSON.stringify(result));
      });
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
  const openEncoded = (path, encodings, useString = false) =>
    h.send({ type: 'command', id: 'test.openEncoded', args: [path, encodings, useString] });
  return { p, h, edit, openEncoded };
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

test('openTextDocument honors URI and filename encodings without switching away from the active editor', async t => {
  const { p, h, openEncoded } = await setup(t);
  const snapshot = { type: 'document', path: p.path, version: 1, languageId: 'javascript',
    text: 'focused', dirty: true, active: true, encoding: 'utf8' };
  h.send(snapshot);
  const path = join(p.root, 'other.txt');
  openEncoded(path, ['utf16le']);
  const first = await h.next('open');
  assert.deepEqual(first, { type: 'open', path, encoding: 'utf16le', background: true, requestId: first.requestId });
  const background = { ...snapshot, path, active: false, dirty: false, languageId: 'plaintext',
    text: '🌏\r\nexample', encoding: 'utf16le', crlf: true };
  h.send(background);
  h.result(first);
  assert.deepEqual(await h.message(), {
    text: background.text, encoding: 'utf16le', version: 1, dirty: false, eol: 2, same: false,
    active: p.path, sameInstance: true, changes: [],
  });

  // Re-decoding is an in-place update even when it also changes text and EOL.
  openEncoded(path, ['utf16be'], true);
  const reopen = await h.next('open');
  assert.equal(reopen.path, path);
  assert.equal(reopen.background, true);
  assert.equal(reopen.encoding, 'utf16be');
  h.send({ ...background, version: 2, encoding: 'utf16be', text: 'decoded\nagain', crlf: false });
  h.result(reopen);
  assert.deepEqual(await h.message(), {
    text: 'decoded\nagain', encoding: 'utf16be', version: 2, dirty: false, eol: 1, same: true,
    active: p.path, sameInstance: true, changes: ['utf16be', 'utf16be'],
  });
  openEncoded(path, ['utf16be', null]);
  const cached = await h.message();
  assert.ok(cached.same && cached.sameInstance);
  assert.deepEqual(cached.changes, []);
  await h.stop();
});

test('only a recognized encoding change rejects a dirty buffer and preserves unsaved text', async t => {
  const { p, h, openEncoded } = await setup(t);
  h.send({ type: 'document', path: p.path, active: true, version: 5, languageId: 'javascript',
    text: 'unsaved 😀', dirty: true, encoding: 'utf8bom' });
  openEncoded(p.path, ['utf8']);
  const denied = await h.message();
  assert.match(denied.error, /dirty.*encoding/i);
  assert.equal(denied.previous.text, 'unsaved 😀');
  assert.equal(denied.previous.encoding, 'utf8bom');
  openEncoded(p.path, ['utf8bom', null, 'unknown-encoding']);
  const cached = await h.message();
  assert.ok(cached.dirty && cached.same && cached.sameInstance);
  assert.equal(cached.text, 'unsaved 😀');
  assert.deepEqual(cached.changes, []);
  await h.stop();
});

test('unsupported encodings fall back to a normal open with the detected encoding', async t => {
  const { p, h, openEncoded } = await setup(t);
  for (const invalid of ['unknown-encoding', 42]) {
    const path = join(p.root, invalid + '.txt');
    writeFileSync(path, Buffer.from('\ufeffdetected', 'utf16le').swap16());
    openEncoded(path, [invalid]);
    const doc = await h.message();
    assert.equal(doc.encoding, 'utf16be');
    assert.equal(doc.text, 'detected');
  }
  await h.stop();
});

test('legacy encodings use the native decoder and UTF-8 reports the BOM actually present', async t => {
  const { p, h, openEncoded } = await setup(t);
  const legacy = [
    ...Array.from({ length: 9 }, (_, i) => 'windows125' + i), 'windows874',
    ...[1, 2, 3, 4, 5, 6, 7, 8, 10, 13, 14, 15, 16].map(i => 'iso8859' + i),
    'macroman', 'cp866', 'koi8r', 'koi8u', 'gbk', 'gb18030', 'big5hkscs', 'shiftjis', 'eucjp', 'euckr',
  ];
  for (const encoding of [...legacy, 'utf8', 'utf8bom']) {
    const path = join(p.root, encoding + '.txt');
    openEncoded(path, [encoding]);
    const request = await h.next('open');
    assert.equal(request.encoding, encoding);
    assert.equal(request.background, true);
    const actual = encoding === 'utf8' ? 'utf8bom' : encoding === 'utf8bom' ? 'utf8' : encoding;
    h.send({ type: 'document', path, version: 1, languageId: 'plaintext',
      text: 'decoded', dirty: false, active: false, encoding: actual });
    h.result(request);
    assert.equal((await h.message()).encoding, actual);
  }
  await h.stop();
});

test('failed and stale decode acknowledgements never return a cached document with the wrong encoding', async t => {
  const { p, h, openEncoded } = await setup(t);
  const doc = { type: 'document', path: p.path, active: true, version: 7, languageId: 'javascript',
    text: 'current', dirty: false, encoding: 'utf8' };
  h.send(doc);
  for (const ok of [false, true]) {
    openEncoded(p.path, ['utf16be']);
    const open = await h.next('open');
    assert.equal(open.background, true);
    assert.equal(open.encoding, 'utf16be');
    if (ok) h.send({ ...doc, version: 6, text: 'stale', encoding: 'utf16be' });
    h.result(open, null, ok);
    const failure = await h.message();
    assert.match(failure.error, /Cannot open.*utf16be/);
    assert.equal(failure.previous.text, 'current');
    assert.equal(failure.previous.version, 7);
  }
  // Even though UTF-8 can be returned for either BOM variant, there still
  // needs to be a fresh snapshot before a reopen can complete.
  openEncoded(p.path, ['utf8bom']);
  const missing = await h.next('open');
  h.result(missing);
  assert.match((await h.message()).error, /Cannot open.*utf8bom/);
  openEncoded(p.path, ['utf8bom']);
  const retry = await h.next('open');
  h.send({ ...doc, encoding: 'utf8bom' });
  h.result(retry);
  const result = await h.message();
  assert.equal(result.version, 7);
  assert.equal(result.encoding, 'utf8bom');
  assert.deepEqual(result.changes, ['utf8bom']);
  assert.ok(result.same);
  await h.stop();
});

test('concurrent openTextDocument calls coalesce matching encodings and serialize distinct decoding requests', async t => {
  const { p, h, openEncoded } = await setup(t);
  openEncoded(p.path, ['utf16be', 'utf16be', 'utf16le']);
  const first = await h.next('open');
  assert.equal(first.encoding, 'utf16be');
  assert.equal(first.background, true);
  const doc = { type: 'document', path: p.path, version: 1, languageId: 'javascript',
    text: 'before', dirty: false, active: false, encoding: 'utf16be' };
  h.send(doc);
  h.result(first);
  const second = await h.next('open');
  assert.equal(second.encoding, 'utf16le');
  h.send({ ...doc, text: 'after', version: 2, encoding: 'utf16le' });
  h.result(second);
  const result = await h.message();
  assert.equal(result.encoding, 'utf16le');
  assert.equal(result.text, 'after');
  assert.ok(result.sameInstance);
  assert.equal(result.active, undefined);
  await h.stop();
});

test('a guess tells what the bytes of a file look like', async t => {
  const p = project(t);
  const h = await launch(t, p);
  const guess = async (name, bytes) => {
    const path = join(p.dir, name);
    writeFileSync(path, bytes);
    h.send({ type: 'guessEncoding', path });
    const answer = await h.next('guessedEncoding');
    assert.equal(answer.path, path);
    return answer.encoding;
  };
  const russian = 'Это простой текст на русском языке. Он достаточно длинный, чтобы его узнать. ';
  const bytes = Buffer.from([...russian.repeat(4)].map(c => {
    const code = c.codePointAt(0);
    return code < 0x80 ? code : code - 0x0410 + 0xc0;
  }));
  assert.equal(await guess('russian.txt', bytes), 'windows1251');
  assert.equal(await guess('unicode.txt', Buffer.from(russian)), 'utf8');
  assert.equal(await guess('wide.txt', Buffer.from('plain', 'utf16le')), 'utf16le');
  assert.equal(await guess('plain.txt', Buffer.from('plain')), undefined);
  h.send({ type: 'guessEncoding', path: join(p.dir, 'missing.txt') });
  assert.equal((await h.next('guessedEncoding')).encoding, undefined);
  await h.stop();
});
