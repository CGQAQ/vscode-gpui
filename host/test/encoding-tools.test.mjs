import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { decodeText } from '../src/text-encoding.mjs';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/encoding-tools-fixture');
const run = (h, options) => h.send({ type: 'command', id: 'test.encodingTools', args: [options] });

function settings(dir, values) {
  mkdirSync(join(dir, '.vscode'), { recursive: true });
  writeFileSync(join(dir, '.vscode', 'settings.json'), JSON.stringify(values));
}

test('closed-file search and workspace edits honor folder, language, BOM and live-model precedence', async t => {
  const p = project(t);
  const other = join(p.dir, 'other');
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([
    { path: p.root, name: 'First' }, { path: other, name: 'Second' },
  ]) };
  settings(p.root, { 'files.encoding': 'windows1252', '[javascript]': { 'files.encoding': 'shiftjis' } });
  settings(other, { 'files.encoding': 'utf16be' });
  const currency = join(p.root, 'money.txt');
  const opened = join(p.root, 'open.txt');
  const utf8 = join(p.root, 'unicode.txt');
  const utf16 = join(other, 'words.txt');
  const original = Buffer.from([0x80, 0x20, 0x78, 13, 10]);
  writeFileSync(currency, original);
  writeFileSync(opened, original);
  writeFileSync(p.path, Buffer.from([0x93, 0x8c, 0x8b, 0x9e, 0x20, 0x78])); // 東京 x
  writeFileSync(utf8, '\uFEFF🍎 x');
  writeFileSync(utf16, Buffer.from('語 x', 'utf16le').swap16());
  const h = await launch(t, p, fixture);
  h.send({ type: 'document', path: opened, version: 3, text: 'live x', languageId: 'plaintext',
    active: true, encoding: 'iso88591', dirty: false });
  run(h, { operation: 'search', pattern: ' x', include: '**/*.{txt,js}' });
  assert.deepEqual(await h.message(), [
    [currency, '€ x', 1], [opened, 'live x', 4], [p.path, '東京 x', 2], [utf8, '🍎 x', 2], [utf16, '語 x', 1],
  ].sort());
  run(h, { operation: 'search', pattern: ' x', include: '**/money.txt', encoding: 'iso88591' });
  assert.deepEqual(await h.message(), [[currency, '\u0080 x', 1]]);
  run(h, { operation: 'search2', pattern: ' x', include: '**/money.txt', encoding: 'ISO-8859-1' });
  assert.deepEqual(await h.message(), [[currency, '\u0080 x', 1]]);
  run(h, { operation: 'search2', pattern: '東京', include: '**/*.js' });
  assert.deepEqual(await h.message(), [[p.path, '東京 x', 0]]);
  run(h, { paths: [currency, p.path, utf8, utf16, opened], end: 0, replacement: '+' });
  const request = await h.next('workspaceEdit');
  assert.deepEqual(request.changes, [
    { path: currency, original: '€ x\r\n', encoding: 'windows1252', text: '+€ x\r\n' },
    { path: p.path, original: '東京 x', encoding: 'shiftjis', text: '+東京 x' },
    { path: utf8, original: '\uFEFF🍎 x', text: '+🍎 x' },
    { path: utf16, original: '語 x', encoding: 'utf16be', text: '+語 x' },
    { path: opened, version: 3, text: '+live x', spans: [{ start: 0, end: 0, length: 1 }] },
  ]);
  h.result(request, null, false);
  assert.equal((await h.message()).ok, false);
  assert.deepEqual(readFileSync(currency), original);
  await h.stop();
});

test('a search match in a closed Shift JIS file can drive an edit without opening it', async t => {
  const p = project(t);
  settings(p.root, { '[javascript]': { 'files.encoding': 'shiftjis' } });
  const path = join(p.root, 'japan.js');
  const bytes = Buffer.from([0x93, 0x8c, 0x8b, 0x9e, 0x20, 0x78, 13, 10]);
  writeFileSync(path, bytes);
  const h = await launch(t, p, fixture);
  run(h, { pattern: '東京', include: '**/japan.js', end: 2, replacement: '日本' });
  const request = await h.next('workspaceEdit');
  assert.deepEqual(request.changes, [
    { path, original: '東京 x\r\n', encoding: 'shiftjis', text: '日本 x\r\n' },
  ]);
  h.result(request);
  assert.deepEqual(await h.message(), { ok: true, hits: [[path, '東京 x', 0]] });
  assert.deepEqual(readFileSync(path), bytes);
  await h.stop();
});

test('diff and resource edits select the source file decoder even after a rename', async t => {
  const p = project(t);
  settings(p.root, { 'files.encoding': 'iso88591', '[javascript]': { 'files.encoding': 'windows1252' } });
  const right = join(p.root, 'right.txt');
  const moved = join(p.root, 'moved.txt');
  const bytes = Buffer.from([0x80, 0xe9, 13, 10]);
  writeFileSync(p.path, bytes);
  writeFileSync(right, bytes);
  const h = await launch(t, p, fixture);
  run(h, { operation: 'diff', paths: [p.path, right], checkRejection: true });
  const batch = await h.next('workspaceEdit');
  assert.deepEqual(batch.changes.map(c => [c.encoding, c.text]), [
    ['windows1252', 'valid €é\r\n'], ['iso88591', '🌍\u0080é\r\n'],
  ]);
  h.result(batch, null, false);
  const diff = await h.next('diff');
  assert.equal(diff.before, '€é\r\n');
  assert.equal(diff.after, '\u0080é\r\n');
  h.result(diff);
  run(h, { paths: [p.path], move: moved, end: 1, replacement: '1' });
  const request = await h.next('resourceEdit');
  assert.deepEqual(request.changes, [
    { path: moved, original: '€é\r\n', encoding: 'windows1252', text: '1é\r\n' },
  ]);
  h.result(request, null, false);
  assert.equal((await h.message()).ok, false);
  assert.deepEqual(readFileSync(p.path), bytes);
  await h.stop();
});

test('malformed multibyte files cannot produce partial workspace edits', async t => {
  const p = project(t);
  settings(p.root, { 'files.encoding': 'shiftjis' });
  const broken = join(p.root, 'broken.txt');
  writeFileSync(broken, Buffer.from([0x82]));
  const h = await launch(t, p, fixture);
  run(h, { paths: [p.path, broken], end: 1, replacement: '!' });
  assert.equal((await h.message()).ok, false);
  assert.equal(readFileSync(p.path, 'utf8'), 'source');
  await h.stop();
});

test('the host accepts every supported native codec for closed files', () => {
  const ids = [
    'utf8', 'utf8bom', 'utf16le', 'utf16be',
    ...Array.from({ length: 9 }, (_, i) => 'windows125' + i), 'windows874',
    ...[1, 2, 3, 4, 5, 6, 7, 8, 10, 13, 14, 15, 16].map(i => 'iso8859' + i),
    'macroman', 'cp866', 'koi8r', 'koi8u', 'gbk', 'gb18030', 'big5hkscs', 'shiftjis', 'eucjp', 'euckr',
  ];
  for (const id of ids) {
    const bytes = id.startsWith('utf16') ? Buffer.from('text', 'utf16le') : Buffer.from('text');
    const decoded = decodeText(id === 'utf16be' ? bytes.swap16() : bytes, id);
    assert.equal(decoded.text, 'text', id);
    assert.equal(decoded.encoding, id.startsWith('utf8') ? undefined : id);
  }
  assert.equal(decodeText(Buffer.from('🍎'), 'utf16be', 'utf8').text, '🍎');
});

test('workspace codecs round-trip BOM, non-Unicode, empty and invalid inputs through the extension API', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const items = [
    ['utf8', '🌱', [240, 159, 140, 177]],
    ['utf8bom', '', [239, 187, 191]],
    ['utf16le', '語', [255, 254, 158, 138]],
    ['utf16be', '語', [254, 255, 138, 158]],
    ['shiftjis', '東京', [147, 140, 139, 158]],
    ['windows1252', '€', [128]],
    ['no-such-codec', 'é', [195, 169]],
  ];
  run(h, { operation: 'codec', items: [
    ...items.flatMap(([encoding, text, bytes]) => [{ encoding, text }, { encoding, bytes }]),
    { bytes: [0, 0, 0, 1, 2, 0, 3] },
  ] });
  const results = await h.message();
  assert.match(results.pop().error, /binary/i);
  assert.deepEqual(results, items.flatMap(([, text, bytes]) => [bytes, text]));
  await h.stop();
});

test('workspace codecs respect per-folder settings, live language, explicit options and detection', async t => {
  const p = project(t);
  const other = join(p.dir, 'other');
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: JSON.stringify([
    { path: p.root, name: 'First' }, { path: other, name: 'Second' },
  ]) };
  settings(p.root, { 'files.encoding': 'windows1252', '[javascript]': { 'files.encoding': 'shiftjis' } });
  settings(other, { 'files.encoding': 'utf8bom', 'files.autoGuessEncoding': true,
    'files.candidateGuessEncodings': ['windows1252'] });
  const path = join(p.root, 'note.txt');
  const peer = join(other, 'note.txt');
  const h = await launch(t, p, fixture);
  run(h, { operation: 'codec', items: [
    { path, text: '€' }, { path: p.path, text: '東京' }, { path: peer, text: 'x' },
    { path, bytes: [254, 255, 138, 158] }, { path, bytes: [239, 187, 191, 97], encoding: 'utf8' },
    { path, bytes: [254, 255, 138, 158], encoding: 'iso88591' },
    { path: join(p.root, '.vscode', 'tasks.json'), text: '€', encoding: 'utf16le' },
    { path: join(other, 'project.code-workspace'), text: 'x' },
    { path: peer, bytes: [67, 97, 102, 233, 32, 128] },
  ] });
  assert.deepEqual(await h.message(), [[128], [147, 140, 139, 158], [239, 187, 191, 120],
    '語', 'a', 'þÿ\u008a\u009e', [226, 130, 172], [120], 'Café €']);
  h.send({ type: 'document', path: p.path, version: 1, text: '', explicitLanguage: true,
    languageId: 'plaintext', active: true, encoding: 'utf8', dirty: false });
  run(h, { operation: 'codec', items: [{ path: p.path, text: '€' }] });
  assert.deepEqual(await h.message(), [[128]]);
  await h.stop();
});
