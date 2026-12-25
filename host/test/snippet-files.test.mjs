import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { project } from './helpers.mjs';
import { createSnippetFiles } from '../dist/snippet-files.mjs';
import { createSnippetMemory } from '../src/snippet-memory.mjs';

function extension(root, snippets) {
  return {
    name: 'demo', identifier: { value: 'test.demo' },
    extensionLocation: { scheme: 'file', fsPath: root }, contributes: { snippets },
  };
}

test('the declarative example provides linked JavaScript placeholders without code activation', async () => {
  const root = realpathSync(fileURLToPath(new URL('../../examples/javascript-snippets/', import.meta.url)));
  const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
  assert.equal(manifest.main, undefined);
  const get = createSnippetFiles([{ ...manifest, extensionLocation: { fsPath: root } }]);
  assert.deepEqual(await get('typescript'), []);
  assert.deepEqual(await get('javascript'), [{
    id: 'javascript-snippets/snippets.code-snippets/Log a named value', name: 'Log a named value', prefix: 'logpair', body: 'console.log("${1:value}", $1);$0',
    description: 'Log a variable alongside its name.', source: 'JavaScript Snippets',
  }, {
    id: 'javascript-snippets/snippets.code-snippets/Log with level', name: 'Log with level', prefix: 'loglevel', body: 'console.${1|log,info,warn,error|}(${2:value});$0',
    description: 'Choose a console method and enter a value.', source: 'JavaScript Snippets',
  }]);
});

test('manifest languages share one lazy cached read and override per-snippet scope', async t => {
  const { root } = project(t);
  const get = createSnippetFiles([extension(root, [
    { language: 'javascript', path: './shared.json' },
    { language: 'typescript', path: 'shared.json' },
    { language: 'javascript', path: 'shared.json' },
  ])]);
  assert.deepEqual(await get('python'), []);
  const path = join(root, 'shared.json');
  writeFileSync(path, JSON.stringify({ Pair: { scope: 'python', prefix: 'p', body: 'pair' } }));
  const [js, ts] = await Promise.all([get('javascript'), get('typescript')]);
  assert.deepEqual(js, [{ id: 'test.demo/shared.json/Pair', name: 'Pair', prefix: 'p', body: 'pair', description: '', source: 'demo' }]);
  assert.deepEqual(ts, js);
  writeFileSync(path, '{}');
  js[0].body = 'changed by consumer';
  assert.equal((await get('typescript'))[0].body, 'pair');
  assert.deepEqual(await get('python'), []);
});

test('JSONC, legacy groups, aliases, multiline bodies, dotted languages and picker-only templates', async t => {
  const { root } = project(t);
  const path = 'shared.code-snippets';
  writeFileSync(join(root, path), '\uFEFF{\n' +
    '  // Grouped snippets also accept trailing commas\n' +
    '  "Group": { "Loop": { "scope":"javascript, typescript", "prefix":["loop","each","loop"],\n' +
    '    "body":["for (;;) {","\\t$0","}"], "description":["Make","loop"], }, },\n' +
    '  "Picker": { "body":"global" },\n}');
  const get = createSnippetFiles([extension(root, [{ path }])]);
  const picker = { id: 'test.demo/shared.code-snippets/Picker', name: 'Picker', prefix: '', body: 'global', description: '', source: 'demo' };
  const loop = { id: 'test.demo/shared.code-snippets/Loop', name: 'Loop', body: 'for (;;) {\n\t$0\n}', description: 'Make\nloop', source: 'demo' };
  assert.deepEqual(await get('python'), [picker]);
  for (const id of ['javascript', 'typescript', 'javascript.embedded']) {
    assert.deepEqual(await get(id), [{ ...loop, prefix: 'loop' }, { ...loop, prefix: 'each' }, picker]);
  }
  assert.deepEqual(await get('javascriptreact'), [picker]);
});

test('absolute paths, traversal, symlink files and linked directories cannot escape the extension', async t => {
  const { dir, root } = project(t);
  const privatePath = join(dir, 'secret.json');
  writeFileSync(privatePath, '{"Secret":{"body":"private"}}');
  mkdirSync(join(root, 'sub'));
  const paths = [privatePath, '../secret.json', './sub/../../secret.json', '..\\secret.json',
    'file://' + privatePath, './missing.json', './sub'];
  if (process.platform !== 'win32') {
    symlinkSync(privatePath, join(root, 'file.json'));
    symlinkSync(dir, join(root, 'linked'));
    paths.push('file.json', 'linked/secret.json');
  }
  writeFileSync(join(root, 'good.json'), '{"Safe":{"body":"ok"}}');
  const snippets = paths.map(path => ({ path, language: 'rust' }));
  snippets.push({ path: 'good.json' }, { path: 'good.json', language: 'rust' });
  const get = createSnippetFiles([extension(root, snippets)]);
  assert.deepEqual((await get('rust')).map(s => s.name), ['Safe']);
  assert.deepEqual(await get('python'), []);
});

test('malformed and oversized files or entries never prevent a valid sibling from loading', async t => {
  const { root } = project(t);
  writeFileSync(join(root, 'bad.json'), '{"Bad":{"body":"not valid",}');
  writeFileSync(join(root, 'large.json'), ' '.repeat(2 * 1024 * 1024) + '{"Large":{"body":"file"}}');
  writeFileSync(join(root, 'entries.json'), JSON.stringify({
    Invalid: { body: ['bad', false] }, Nul: { body: '\0' }, Missing: {}, Other: null,
    Scope: { body: 'bad', prefix: 3 }, Huge: { body: 'a'.repeat(65537) },
    Good: { prefix: 'ok', body: 'kept' },
  }));
  const get = createSnippetFiles([{}, extension(root, [null, {}, { path: 123 },
    ...['bad.json', 'large.json', 'entries.json'].map(path => ({ language: 'go', path })),
  ])]);
  assert.deepEqual(await get('go'), [{ id: 'test.demo/entries.json/Good', name: 'Good', prefix: 'ok', body: 'kept', description: '', source: 'demo' }]);
});

test('total entry counts stay bounded across repeated lookups', async t => {
  const { root } = project(t);
  const get = createSnippetFiles([extension(root, [{ language: 'css', path: 'many.json' }])]);
  const snippets = {};
  for (let i = 0; i < 10_010; ++i) snippets['item' + i] = { body: 'x', prefix: 'test' };
  writeFileSync(join(root, 'many.json'), JSON.stringify(snippets));
  assert.equal((await get('css')).length, 10_000);
  assert.equal((await get('css')).length, 10_000);
});

test('multiple aliases cannot multiply a small file into an unbounded result', async t => {
  const { root } = project(t);
  const get = createSnippetFiles([extension(root, [{ language: 'css', path: 'aliases.json' }])]);
  const body = 'x'.repeat(64 * 1024);
  const prefix = Array.from({ length: 32 }, (_, i) => 'p' + i);
  const snippets = {};
  for (let i = 0; i < 9; ++i) snippets['item' + i] = { body, prefix };
  writeFileSync(join(root, 'aliases.json'), JSON.stringify(snippets));
  const result = await get('css');
  assert.ok(result.length > 0 && result.length < 9 * prefix.length);
  assert.ok(result.length * body.length <= 16 * 1024 * 1024);
  assert.equal((await get('css')).length, result.length);
});

test('snippet filenames and full paths honor include and exclude globs independently of cached language', async t => {
  const { root } = project(t);
  writeFileSync(join(root, 'filtered.json'), JSON.stringify({
    Spec: { body: 'ok', include: '*.spec.js', exclude: ['**/vendor/**', 'skip.*'] },
    App: { body: 'ok', include: ['**/app/*.js'] },
  }));
  const get = createSnippetFiles([extension(root, [{ language: 'javascript', path: 'filtered.json' }])]);
  const names = async path => (await get('javascript', join(root, path))).map(item => item.name);
  assert.deepEqual(await names('app/TASK.SPEC.JS'), ['App', 'Spec']);
  assert.deepEqual(await names('app/skip.spec.js'), ['App']);
  assert.deepEqual(await names('vendor/task.spec.js'), []);
  assert.deepEqual(await names('app/other.ts'), []);
});

test('hidden snippets stay out of answers, and those that were used last come first', async t => {
  const { dir, root } = project(t);
  const snippets = Object.fromEntries(['One', 'Two', 'Three'].map(name => [name, { isFileTemplate: true, prefix: [name, name + '2'], body: name }]));
  writeFileSync(join(root, 'a.json'), JSON.stringify(snippets));
  const file = join(dir, 'snippets.json'), memory = createSnippetMemory(file);
  const get = createSnippetFiles([extension(root, [{ language: 'go', path: 'a.json' }])], undefined, [], memory);
  const names = async options => (await get('go', '', options)).map(({ name, hidden }) => name + (hidden ? ' hidden' : ''));
  const all = ['One', 'One', 'Three', 'Three', 'Two', 'Two'];
  assert.deepEqual(await names(), all);
  get.hide('test.demo/a.json/One', true);
  assert.deepEqual(await names(), all.slice(2));
  assert.deepEqual(await names({ all: true }), ['One hidden', 'One hidden', ...all.slice(2)]);
  // Another window can write it.
  createSnippetMemory(file).use('test.demo/a.json/Three');
  get.use('test.demo/a.json/Two');
  assert.deepEqual(await names({ all: true }), ['Two', 'Two', 'Three', 'Three', 'One hidden', 'One hidden']);
  // What a file can start with keeps its order.
  assert.deepEqual((await get.templates()).map(({ name }) => name), all.slice(2));
  get.hide('test.demo/a.json/One', false);
  assert.deepEqual(await names(), ['Two', 'Two', 'Three', 'Three', 'One', 'One']);
  for (let i = 0; i < 101; i++) memory.use('other' + i);
  assert.equal(memory.read().used.length, 100);
  assert.deepEqual(await names(), all);
  // A damaged file does no harm.
  writeFileSync(file, '{"hidden": [1, "test.demo/a.json/Two"], "used": ');
  assert.deepEqual(await names(), all);
});
