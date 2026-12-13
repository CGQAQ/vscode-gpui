import assert from 'node:assert/strict';
import { mkdirSync, symlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const languageId = 'gpui-comments';
const declared = { line: '!!', noIndent: true, block: ['<*', '*>'] };
const actions = ['commentLine', 'addCommentLine', 'removeCommentLine', 'blockComment'].map(id => 'editor.action.' + id);

async function setup(t, extension = 'demo-comments') {
  const p = project(t);
  const h = await launch(t, p, resolve('test/comments-fixture'));
  const path = join(p.root, 'text.' + extension);
  const doc = { type: 'document', path, version: 3, text: 'α 😀\r\nβ', active: true, languageId: 'plaintext' };
  const run = (...args) => h.send({ type: 'command', id: 'test.comments', args });
  h.send(doc);
  return { h, run, doc };
}

test('JSONC comment syntax is available before activation and dynamic registrations restore the preceding rules', async t => {
  const { h, run, doc } = await setup(t);
  assert.deepEqual(h.ready.comments, { [languageId]: declared });
  assert.deepEqual(await h.next('mode'), { type: 'mode', languageId, path: doc.path, version: 3 });
  const update = async (action, arg, expected) => {
    run(action, arg);
    assert.deepEqual(await h.next('languageComments'), { type: 'languageComments', languageId, comments: expected });
    assert.equal((await h.message()).languageId, languageId);
  };
  await update('register', { lineComment: '#' }, { line: '#' });
  await update('register', { blockComment: ['(*', '*)'] }, { block: ['(*', '*)'] });
  await update('dispose', 1, { line: '#' });
  await update('dispose', 0, declared);
  run('register', { lineComment: '//\n', blockComment: ['', '*/'] });
  await h.message();
  await update('register', { lineComment: '!' }, { line: '!' });
  await update('dispose', 3, declared);
  await h.stop();
});

test('removing a runtime-only configuration restores the native fallback', async t => {
  const { h, run } = await setup(t, 'txt');
  run('register', { lineComment: '//' });
  assert.equal((await h.next('languageComments')).comments.line, '//');
  await h.message();
  run('dispose', 0);
  assert.deepEqual(await h.next('languageComments'), { type: 'languageComments', languageId: 'plaintext' });
  await h.message();
  await h.stop();
});

test('comment commands resolve only after a versioned editor edit and selections reach the extension', async t => {
  const { h, run, doc } = await setup(t);
  run('commands', actions);
  assert.deepEqual((await h.message()).sort(), [...actions].sort());
  for (const [i, command] of actions.entries()) {
    run(command);
    const edit = await h.next('editorCommand');
    assert.equal(edit.command, command);
    assert.equal(edit.version, 3 + i);
    assert.equal(edit.path, doc.path);
    const text = '!! α 😀\r\nβ';
    h.send({ ...doc, version: edit.version + 1, text, dirty: true,
      anchor: { line: 0, character: 7 }, activePosition: { line: 0, character: 5 } });
    h.result(edit);
    assert.deepEqual(await h.message(), { text, languageId, version: edit.version + 1, selected: ['😀'] });
  }
  await h.stop();
});

test('snippet variables use the same declared and dynamic comment syntax', async t => {
  const { h, run, doc } = await setup(t);
  run('snippet');
  const first = await h.next('edit');
  assert.equal(first.text, '!! <* *>' + doc.text);
  h.result(first, null, false);
  await h.message();
  run('register', { lineComment: '#', blockComment: ['(*', '*)'] });
  await h.message();
  run('snippet');
  const second = await h.next('edit');
  assert.equal(second.text, '# (* *)' + doc.text);
  h.result(second, null, false);
  await h.message();
  await h.stop();
});

test('configuration declarations cannot read outside an extension or accept malformed comment delimiters', async t => {
  const p = project(t);
  const folder = join(p.dir, 'extension');
  mkdirSync(folder);
  const file = join(p.dir, 'other.json');
  writeFileSync(file, JSON.stringify({ comments: { lineComment: 'forbidden' } }));
  const files = ['../other.json', 'bad.json', 'missing.json', 'invalid.json'];
  if (process.platform !== 'win32') {
    symlinkSync(file, join(folder, 'linked.json'));
    files.push('linked.json');
  }
  writeFileSync(join(folder, 'bad.json'), '{');
  writeFileSync(join(folder, 'invalid.json'), JSON.stringify({ comments: { lineComment: '\n', blockComment: [''] } }));
  writeFileSync(join(folder, 'package.json'), JSON.stringify({
    name: 'comments-invalid', publisher: 'test', version: '1.0.0', engines: { vscode: '^1.100.0' },
    contributes: { languages: files.map((configuration, i) => ({ id: 'unsafe' + i, configuration })) },
  }));
  const h = await launch(t, p, folder);
  assert.equal(h.ready.comments, undefined);
  await h.stop();
});

test('a provider editor is targeted by full URI, model and version', async t => {
  const h = await launch(t, project(t), resolve('test/comments-fixture'), resolve('test/virtual-fixture'));
  h.command('test.openScratch');
  const open = await h.next('virtualDocument');
  const { model, uri, version } = open;
  assert.ok(open.writable);
  h.send({ type: 'tabs', active: 0, tabs: [{ id: 'scratch', kind: 'virtual', uri, title: open.title }] });
  h.result(open);
  h.send({ type: 'command', id: 'test.comments', args: ['editor.action.commentLine'] });
  const edit = await h.next('editorCommand');
  assert.equal(edit.uri, uri);
  assert.equal(edit.model, model);
  assert.equal(edit.version, version);
  assert.equal(edit.path, undefined);
  h.send({ type: 'virtualChanged', uri, model, version: version + 1, text: '# Hello 😀\nWorld', dirty: true });
  h.result(edit);
  assert.equal((await h.message()).text, '# Hello 😀\r\nWorld');
  await h.stop();
});

test('declared and runtime bracket pairs compose independently of comment settings and support an empty override', async t => {
  const { h, run } = await setup(t);
  const pairs = [['{{', '}}'], ['begin', 'end']];
  assert.deepEqual(h.ready.brackets, { [languageId]: pairs });
  const update = async (action, arg, expected) => {
    run(action, arg);
    assert.deepEqual(await h.next('languageBrackets'), { type: 'languageBrackets', languageId, brackets: expected });
    await h.message();
  };
  run('brackets', [['', ']']]);
  await h.message();
  await update('brackets', [['<', '>']], [['<', '>']]);
  run('register', { lineComment: '##' });
  assert.equal((await h.next('languageComments')).comments.line, '##');
  await h.message();
  await update('brackets', [], []);
  await update('dispose', 3, [['<', '>']]);
  await update('dispose', 1, pairs);
  run('snippet');
  const edit = await h.next('edit');
  assert.ok(edit.text.startsWith('## '));
  h.result(edit, null, false);
  await h.message();
  await h.stop();
});

test('extensions can navigate and select brackets with live document versions and UTF-16 selection replies', async t => {
  const { h, run, doc } = await setup(t);
  const ids = ['jumpToBracket', 'selectToBracket', 'removeBrackets'].map(n => 'editor.action.' + n);
  run('commands', ids);
  assert.deepEqual((await h.message()).sort(), [...ids].sort());
  for (const [index, command] of ids.entries()) {
    run(command, { selectBrackets: false });
    const request = await h.next('editorCommand');
    assert.equal(request.command, command);
    assert.equal(request.version, doc.version);
    assert.equal(request.path, doc.path);
    assert.equal(request.excludeBrackets, index === 1 || undefined);
    h.send({ type: 'selection', path: doc.path, version: doc.version,
      anchor: { line: 0, character: 4 }, activePosition: { line: 0, character: 2 } });
    h.result(request);
    assert.deepEqual((await h.message()).selected, ['😀']);
  }
  await h.stop();
});
