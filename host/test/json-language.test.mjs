import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });
const enabled = { type: 'boolean', default: true, description: 'Run locally.' };
const schema = { type: 'object', properties: { enabled } };
async function editor(t, setup = () => {}) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_JSON: '1' };
  const write = (path, text) => writeFileSync(join(p.root, path), typeof text === 'string' ? text : JSON.stringify(text));
  mkdirSync(join(p.root, '.vscode'));
  setup(write, p);
  const h = await launch(t, p);
  assert.deepEqual(h.ready.extensions, []);
  let version = 0, session = 0;
  function edit(name, text, position = pos(0, 0), active = true) {
    const doc = {
      type: 'document', path: join(p.root, name), version: ++version, languageId: 'plaintext',
      text, dirty: true, active, anchor: position, activePosition: position,
    };
    h.send(doc);
    return doc;
  }
  async function ask(type, doc, extra = {}) {
    h.send({ type, path: doc.path, version: doc.version, position: doc.activePosition, session: ++session, ...extra });
    if (type === 'language') return (await h.next('lookup')).markdown;
    return (await h.next(type)).items;
  }
  async function diagnostics(path) {
    for (;;) {
      const { items } = await h.next('diagnostics');
      if (!path || items.some(item => item.path === path)) return items.filter(item => !path || item.path === path);
    }
  }
  // The first settings file asks the window for all of its settings.
  const settings = async () => h.result(await h.next('schemaParts'), { settings: [], themes: [], commands: {}, keys: [] });
  return { h, edit, ask, diagnostics, settings, ...suggestions(h) };
}

test('built-in JSON and TypeScript do not displace a user extension or alter its root index', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_JSON: '1', CODE_GPUI_BUILTIN_TYPESCRIPT: '1' };
  const h = await launch(t, p, resolve('test/fixture'));
  assert.equal(h.ready.extensions.length, 1);
  assert.equal(h.ready.extensions[0].root, 0);
  await h.stop();
});

test('local JSON schema drives native snippet completion, hover and diagnostics with unsaved UTF-16 text', async t => {
  const { h, edit, ask, diagnostics, suggest, accept } = await editor(t, write => {
    write('local.json', { type: 'object', properties: { enabled: { $ref: './options.json' } } });
    write('options.json', enabled);
    write('config.json', '{}');
  });
  const source = '{"$schema":"./local.json", "en"}';
  const doc = edit('config.json', source, pos(0, source.length - 2));
  assert.equal((await h.next('mode')).languageId, 'json');
  const items = await suggest(doc);
  assert.equal(items[0].label, 'enabled');
  const change = await accept();
  assert.equal(change.text, '{"$schema":"./local.json", "enabled": true}');
  assert.ok(change.tabstops.length);
  h.result(change, null, false);
  await diagnostics(doc.path);
  const invalid = '{"$schema":"./local.json", "🌍":1, "enabled":42}';
  const next = edit('config.json', invalid, pos(0, invalid.indexOf('enabled') + 2));
  assert.match(await ask('language', next, { feature: 'hover' }), /Run locally/);
  const [issue] = await diagnostics(next.path);
  assert.match(issue.message, /boolean/);
  assert.equal(issue.character, invalid.indexOf('42'));
  assert.equal(issue.source, 'json');
  edit('config.json', change.text);
  assert.deepEqual(await diagnostics(), []);
  assert.equal(readFileSync(next.path, 'utf8'), '{}');
  await h.stop();
});

test('inline and relative json.schemas settings support JSONC, hierarchical symbols, colors and formatting', async t => {
  const { h, edit, ask } = await editor(t, write => {
    write('option.schema.json', schema);
    write('.vscode/settings.json', { 'editor.tabSize': 2, 'json.schemas': [
      { fileMatch: ['options.json'], url: './option.schema.json' },
      { fileMatch: ['sample.jsonc'], schema: {
        type: 'object', properties: { color: { type: 'string', format: 'color-hex' }, enabled },
      } },
    ] });
  });
  const local = edit('options.json', '{"enabled":false}', pos(0, 4));
  assert.match(await ask('language', local, { feature: 'hover' }), /Run locally/);
  const source = '{\r\n// note\r\n"enabled":true,"color":"#ff6633","nested":{"id":"x"},\r\n}';
  const doc = edit('sample.jsonc', source, pos(2, 3));
  assert.match(await ask('language', doc, { feature: 'hover' }), /Run locally/);
  const items = await ask('documentSymbols', doc);
  assert.ok(items.some(item => item.name === 'id' && item.container === 'nested'));
  assert.deepEqual((await ask('documentColors', doc))[0].color, { red: 1, green: 0.4, blue: 0.2, alpha: 1 });
  assert.ok((await ask('foldingRanges', doc)).some(item => item.start === 0));
  assert.ok((await ask('selectionRanges', doc)).length >= 2);
  h.send({ type: 'format', path: doc.path, part: false });
  const formatted = await h.next('edit');
  assert.equal(formatted.version, doc.version);
  assert.match(formatted.text, /\r\n  "enabled": true,\r\n/);
  assert.match(formatted.text, /\/\/ note/);
  h.result(formatted);
  await h.stop();
});

test('JSON flags comments and trailing commas, JSONC and VS Code settings permit both', async t => {
  // It says which schema belongs to which file of the editor.
  const { h, edit, diagnostics, settings } = await editor(t, (_write, p) => { p.env.CODE_GPUI_BUILTIN_EXTENSIONS = 'configuration-editing'; });
  const source = '{\n// a comment\n"x":true,\n}';
  const first = edit('plain.json', source);
  assert.equal((await h.next('mode')).languageId, 'json');
  const issues = await diagnostics(first.path);
  assert.ok(issues.some(i => /comment/i.test(i.message)));
  assert.ok(issues.some(i => /trailing comma/i.test(i.message)));
  edit('plain.json', '{"x":true}');
  assert.deepEqual(await diagnostics(), []);
  for (const name of ['example.jsonc', '.vscode/settings.json', 'tsconfig.json', 'folder.code-workspace']) {
    const bad = edit(name, '{"x": }');
    while ((await h.next('mode')).path !== bad.path) { /* prior edits */ }
    if (name.endsWith('settings.json')) await settings();
    assert.ok((await diagnostics(bad.path)).every(i => i.source === 'jsonc'));
    edit(name, source);
    // Only a schema can allow the comma, as those of the editor's own files do.
    const rest = (await diagnostics()).filter(i => i.path === bad.path);
    const wanted = { '.vscode/settings.json': [], 'folder.code-workspace': ['Missing property "folders".'] }[name];
    assert.deepEqual(rest.map(i => i.message), wanted ?? ['Trailing comma']);
    assert.ok(rest.every(i => i.severity === 'warn'));
  }
  await h.stop();
});

test('changes to an unsaved local schema refresh validation and hover without modifying the original', async t => {
  const { h, edit, ask, diagnostics, settings } = await editor(t, write => write('schema.json', schema));
  const doc = edit('settings.json', '{"$schema":"./schema.json", "enabled":42}', pos(0, 31));
  await settings();
  assert.match((await diagnostics(doc.path))[0].message, /boolean/);
  const other = edit('schema.json', JSON.stringify({ properties: { enabled: {
    type: 'number', description: 'Run every minute.',
  } } }), undefined, false);
  assert.match(await ask('language', doc, { feature: 'hover' }), /Run every minute/);
  assert.deepEqual(await diagnostics(), []);
  assert.deepEqual(JSON.parse(readFileSync(other.path, 'utf8')), schema);
  h.send({ type: 'close', path: other.path });
  assert.match((await diagnostics(doc.path))[0].message, /boolean/);
  await h.stop();
});

test('JSON schemas can be in other folders, and a missing or broken one says so', async t => {
  const { h, edit, ask, diagnostics } = await editor(t, (write, p) => {
    mkdirSync(join(p.root, 'nested'));
    write('../outside.json', schema);
    write('nested/schema.json', schema);
    write('nested/broken.json', '{"type":');
  });
  for (const url of ['../outside.json', './nested/schema.json']) {
    const text = JSON.stringify({ $schema: url, enabled: 42 });
    const doc = edit('test.json', text, pos(0, text.indexOf('enabled') + 2));
    assert.match(await ask('language', doc, { feature: 'hover' }), /Run locally/);
    assert.match((await diagnostics(doc.path))[0].message, /boolean/);
  }
  for (const [url, problem] of [['./none.json', /Unable to load schema from .*none\.json.*ENOENT/], ['./nested', /not a file/], ['./nested/broken.json', /Unable to parse content/]]) {
    const [issue] = await diagnostics(edit('test.json', JSON.stringify({ $schema: url, enabled: 42 })).path);
    assert.match(issue.message, problem);
  }
  await h.stop();
});

test('JSON formatting uses only the selected lines and respects per-language format on save', async t => {
  const { h, edit } = await editor(t, write => {
    write('.vscode/settings.json', { '[json]': {
      'editor.formatOnSave': true, 'editor.tabSize': 2, 'editor.defaultFormatter': 'gpui.json-language-features',
    } });
  });
  const doc = edit('lines.json', '{\n  "a":1,\n  "b":2\n}', pos(1, 2));
  h.send({ type: 'format', path: doc.path, part: true });
  const line = await h.next('edit');
  assert.equal(line.text, '{\n  "a": 1,\n  "b":2\n}');
  h.send({ ...doc, version: 2, text: line.text });
  h.result(line);
  h.send({ type: 'prepareSave', path: doc.path, version: 2, session: 9, reason: 'manual' });
  const save = await h.next('edit');
  assert.equal(save.saveSession, 9);
  assert.equal(save.text, '{\n  "a": 1,\n  "b": 2\n}');
  h.send({ ...doc, version: 3, text: save.text });
  h.result(save);
  assert.equal((await h.next('preparedSave')).version, 3);
  await h.stop();
});
