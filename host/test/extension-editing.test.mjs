import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project, suggestions } from './helpers.mjs';

const pos = (line, character) => ({ line, character });

async function editor(t, extensions, bundled = 'extension-editing') {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_JSON: '1', CODE_GPUI_BUILTIN_EXTENSIONS: bundled };
  const h = await launch(t, p, ...extensions(p));
  let version = 0, session = 0;
  function edit(name, text, find = '') {
    const before = text.slice(0, text.indexOf(find) + find.length).split('\n');
    const position = pos(before.length - 1, before.at(-1).length);
    const doc = {
      type: 'document', path: join(p.root, name), version: ++version, languageId: name.endsWith('.md') ? 'markdown' : 'plaintext',
      text, dirty: true, active: true, anchor: position, activePosition: position,
    };
    h.send(doc);
    return doc;
  }
  async function hover(doc) {
    h.send({ type: 'language', feature: 'hover', path: doc.path, version: doc.version, position: doc.activePosition, session: ++session });
    return (await h.next('lookup')).markdown;
  }
  // Two extensions report about one file, each when it is ready.
  async function problems(doc, ...expected) {
    for (;;) {
      const items = (await h.next('diagnostics')).items.filter(item => item.path === doc.path);
      if (expected.every(text => items.some(item => item.message.includes(text)))) return items;
    }
  }
  return { h, edit, hover, problems, ...suggestions(h) };
}

test('manifests of extensions have completions, hovers and problems from the schema and the linter of VS Code', async t => {
  const { h, edit, hover, problems, suggest } = await editor(t, () => []);
  const manifest = JSON.stringify({
    name: 'sample', publisher: 'gpui', version: '1.0.0', description: 'Sample', engines: { vscode: '^1.100.0' },
    icon: 'picture.svg', main: './extension.js', activationEvents: ['*'],
    contributes: {
      commands: [{ command: 'sample.run', title: 5 }],
      menus: { 'editor/title': [{ command: 'sample.run', when: 'resourceExtname == .md && (isWindows' }] },
    },
  }, null, 2);
  const doc = edit('package.json', manifest, '"contributes');
  assert.match(await hover(doc), /All contributions of the VS Code extension/);
  const items = await problems(doc, 'SVGs', '\'*\' activation', 'Incorrect type');
  const clause = items.find(item => item.source !== 'json' && item.line === manifest.split('\n').findIndex(line => line.includes('"when"')));
  assert.ok(clause, 'The incomplete condition is marked: ' + JSON.stringify(items));

  const empty = '{\n  "engines": { "vscode": "^1.100.0" },\n  "contributes": {\n    ""\n  }\n}';
  const labels = (await suggest(edit('package.json', empty, '    "'))).map(item => item.label);
  for (const name of ['commands', 'menus', 'viewsContainers', 'debuggers', 'taskDefinitions', 'themes', 'grammars']) {
    assert.ok(labels.includes(name), name + ' in ' + labels.join(' '));
  }
  await h.stop();
});

test('themes and language configurations use schemas of VS Code', async t => {
  const { h, edit, problems, suggest } = await editor(t, () => []);
  const theme = '{\n  "colors": {\n    "editor.back"\n  }\n}';
  assert.ok((await suggest(edit('night-color-theme.json', theme, '"editor.back')))
    .some(item => item.label === 'editor.background'));
  const language = edit('language-configuration.json', '{ "brackets": 5 }');
  assert.equal((await problems(language, 'Incorrect type'))[0].source, 'jsonc');
  await h.stop();
});

test('schemas that an extension brings apply to its files and stay inside its folder', async t => {
  const { h, edit, hover, problems } = await editor(t, p => {
    const root = join(p.root, 'schemas');
    mkdirSync(join(root, 'files'), { recursive: true });
    const write = (name, value) => writeFileSync(join(root, name), JSON.stringify(value));
    write('package.json', {
      name: 'schemas', publisher: 'test', version: '1.0.0', engines: { vscode: '*' },
      contributes: { jsonValidation: [
        { fileMatch: ['*.sample.json', '!no.sample.json'], url: './files/sample.json' },
        { fileMatch: 'outside.json', url: './../outside-schema.json' },
        { fileMatch: 'remote.json', url: 'https://example.com/schema.json' },
      ] },
    });
    write('files/sample.json', { type: 'object', properties: { size: { $ref: './size.json' } } });
    write('files/size.json', { type: 'number', description: 'How big it is.' });
    writeFileSync(join(p.root, 'outside-schema.json'), JSON.stringify({ type: 'number' }));
    return [root];
  }, '');
  const doc = edit('one.sample.json', '{ "size": "big" }', '"size');
  assert.match(await hover(doc), /How big it is/);
  assert.match((await problems(doc, 'Incorrect type'))[0].message, /number/);
  for (const name of ['no.sample.json', 'outside.json', 'remote.json']) {
    const other = edit(name, '{ "size": "big" }', '"size');
    assert.equal(await hover(other), '');
  }
  await h.stop();
});

test('the readme of an extension is checked for pictures and tags that a gallery refuses', async t => {
  const { h, edit, problems } = await editor(t, p => {
    writeFileSync(join(p.root, 'package.json'), JSON.stringify({ name: 'sample', publisher: 'gpui', version: '1.0.0', engines: { vscode: '*' } }));
    return [];
  });
  const lines = ['# Sample', '', '![fine](https://example.com/a.png)', '![old](http://example.com/a.png)', '![drawn](https://example.com/a.svg)', '',
    '<!-- <svg></svg> -->', '<p>text <img alt="a" src="https://example.com/b.svg"></p>', '', '<svg width="1"></svg>', ''];
  const doc = edit('README.md', lines.join('\n'));
  const items = await problems(doc, 'Embedded SVGs');
  assert.deepEqual(items.map(item => item.line).sort(), [3, 4, 7, 9], JSON.stringify(items));
  await h.stop();
});
