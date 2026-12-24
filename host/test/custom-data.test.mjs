import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

async function editor(t, languageId, settings = {}, files = {}) {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_CSS: '1', CODE_GPUI_BUILTIN_HTML: '1' };
  mkdirSync(join(p.root, '.vscode'));
  for (const [name, content] of Object.entries({ '.vscode/settings.json': settings, ...files })) writeFileSync(join(p.root, name), JSON.stringify(content));
  const h = await launch(t, p, resolve('test/custom-data-fixture'));
  let version = 0;
  const { suggest } = suggestions(h);
  function edit(text, character = text.length) {
    const position = { line: 0, character };
    const doc = { type: 'document', path: join(p.root, 'birds.' + languageId), version: ++version, languageId, text, dirty: true, active: true,
      anchor: position, activePosition: position };
    h.send(doc);
    return doc;
  }
  return { h, edit, root: p.root, names: async (...args) => (await suggest(edit(...args))).map(item => item.label) };
}

test('extensions add properties and at-rules to CSS', async t => {
  const { h, names, edit } = await editor(t, 'css');
  assert.ok((await names('a { wing }', 8)).includes('wing-span'));
  assert.ok((await names('a { wing-span: }', 15)).includes('huge'));
  const doc = edit('a { wing-span: huge }', 6);
  h.send({ type: 'language', path: doc.path, version: doc.version, position: doc.activePosition, session: 90, feature: 'hover' });
  assert.match((await h.next('lookup')).markdown, /How wide a bird is/);
  // Files outside of the extension are not its own.
  assert.ok(!(await names('a { sem }', 7)).includes('semantic-test'));
  await h.stop();
});

test('extensions and folders add tags to HTML, also while the editor runs', async t => {
  const own = name => ({ version: 1.1, tags: [{ name, attributes: [] }] });
  const { h, names, root } = await editor(t, 'html', { 'html.customData': ['./tags.json'] }, { 'tags.json': own('my-egg') });
  let list = await names('<my');
  assert.ok(list.includes('my-bird') && list.includes('my-egg'));
  assert.ok((await names('<my-bird so', 11)).includes('song'));
  writeFileSync(join(root, 'tags.json'), JSON.stringify(own('my-nest')));
  for (let i = 0; i < 50 && !list.includes('my-nest'); i++) list = await names('<my');
  assert.ok(list.includes('my-nest') && !list.includes('my-egg'));
  await h.stop();
});
