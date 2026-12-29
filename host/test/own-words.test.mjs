import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { build } from 'esbuild';
import { useWords } from '../build-words.mjs';
import { source } from '../code-oss.mjs';
import { changeTexts, translator } from '../src/schema-texts.mjs';
import { speaker } from '../src/words.mjs';
import { bundled, commands, described, parts, said } from '../ui-words.mjs';
import { launch, project } from './helpers.mjs';

const table = {
  modules: ['vs/menu', 'vs/files'],
  words: {
    Deny: [[0, 'deny'], [1, 'deny'], [1, 'denyToo']], 'Show All...': [[0, 'all']], 'Rename {0} to {1}': [[1, 'rename']],
    'Open {1}': [[1, 'open']], Empty: [[0, 'empty']], Gone: [[1, 'gone']],
  },
};
const contents = {
  'vs/menu': { deny: 'Weigern', all: '&&Alle anzeigen...', empty: ' ' },
  'vs/files': { deny: 'Verweigern', denyToo: 'Verweigern(&&V)', rename: 'Aus {0} wird {1}', open: '{1} öffnen', gone: 7 },
};

test('texts come from a pack by their words, with names at their places', () => {
  const say = speaker(table, contents), [from, to] = ['a.txt', '$1 {0}'];
  assert.deepEqual(['Deny', '&&Deny', 'Show All...', 'Show All…', 'Empty', 'Gone', 'Else'].map(text => say(text)),
    ['Verweigern', 'Verweigern', 'Alle anzeigen...', 'Alle anzeigen...', 'Empty', 'Gone', 'Else']);
  assert.equal(say`Rename ${from} to ${to}`, 'Aus a.txt wird $1 {0}');
  assert.equal(say`Open ${from}`, 'a.txt öffnen');
  assert.equal(say`Close ${from}\n`, 'Close a.txt\n');
});

test('without a pack all texts stay as they are', () => {
  const say = speaker(table, undefined), name = 'a.txt';
  assert.equal(say('Deny'), 'Deny');
  assert.equal(say('&&Deny'), '&&Deny');
  assert.equal(say`Rename ${name} to ${2}`, 'Rename a.txt to 2');
});

test('the table is made from what the host says', () => {
  assert.deepEqual(said("say('Deny'); say(`Plain`); say`Rename ${a} to ${b.c('x')}`; tell('No'); say(more);"),
    ['Deny', 'Plain', 'Rename {0} to {1}']);
  assert.deepEqual(commands("[id, 'Accounts: Manage Accounts', run], 'plain text', 'Test: Select Default Profile'"),
    ['Accounts: Manage Accounts', 'Test: Select Default Profile']);
});

test('texts of the extensions of Code OSS are their own names', () => {
  assert.deepEqual(bundled(`vscode.l10n.t('Pull'); l10n.t('Pull {0}', name); l10n.t('{0} Fetch all', '$(cloud-download)'); l10n.t('{0} files', count);
    l10n.t({ message: 'Yes', comment: 'A button' }); l10n.t({ message: '{0} by {1}', args: [icon, who], comment: ['One. ', 'Two.'] }); other.t('No');`), [
    ['Pull', 'Pull'], ['Pull {0}', 'Pull {0}'], ['{0} Fetch all', '{0} Fetch all'], ['{0} Fetch all', 'Fetch all'], ['{0} files', '{0} files'],
    ['Yes/A button', 'Yes'], ['{0} by {1}/One. Two.', '{0} by {1}'], ['{0} by {1}/One. Two.', 'by {1}'],
  ]);
  assert.deepEqual(parts('Nothing.\n[Clone](command:git.clone)\nMore [here](https://a.test).'), [[0, 'Nothing.'], [1, 'Clone']]);
  assert.deepEqual(parts('One.\nTwo.'), []);
});

const declared = {
  modules: ['vs/files', 'vs/more'],
  texts: {
    'Saves after `#files.delay#` or never.': [0, 'save', '`#files.delay#`', 'never'], Off: [0, 'off'], 'One line.': [1, 'one'],
    'the path.': [1, 'path'], '`${cwd}`: the folder.': [1, 'cwd'],
  },
};
const long = 'One line.\n- `${path}`: the path.\n- `${cwd}`: the folder.\n\nMore';

test('schemas are translated text by text and line by line, and never their values', () => {
  const found = { 'vs/files': { save: 'Nie ({1}) oder nach {0} {7}', off: ' ' }, 'vs/more': { one: 'Eine Zeile.', path: 'der Pfad.' } };
  const translate = translator(declared, module => found[module]);
  assert.deepEqual(changeTexts({
    type: 'object', description: 'Saves after `#files.delay#` or never.', default: { description: 'One line.' },
    properties: { description: { markdownDescription: long, enum: ['One line.'], enumDescriptions: ['One line.', 'Off', null, 'Other'] } },
    defaultSnippets: [{ label: 'One line.', body: { description: 'One line.' } }], constructor: { title: 'constructor' },
  }, translate), {
    type: 'object', description: 'Nie (never) oder nach `#files.delay#` {7}', default: { description: 'One line.' },
    properties: { description: {
      markdownDescription: 'Eine Zeile.\n- `${path}`: der Pfad.\n- `${cwd}`: the folder.\n\nMore',
      enum: ['One line.'], enumDescriptions: ['Eine Zeile.', 'Off', null, 'Other'],
    } },
    defaultSnippets: [{ label: 'Eine Zeile.', body: { description: 'One line.' } }], constructor: { title: 'constructor' },
  });
});

test('the window has a table of what describes its settings', () => {
  const table = JSON.parse(described(['files.save', 'files.other', 'git.path', 'git.cloud', 'files.long', 'files.gone', 'files.cloud', 'editor.wrappingIndent'], {
    'files.save': { markdownDescription: 'Saves after `#files.delay#` or never.', enum: ['off', 'on'], enumDescriptions: ['Off', 'Unknown'] },
    'files.other': { description: 'Unknown' }, 'files.cloud': { description: 'One line.\nA service of Microsoft.' },
    'editor.wrappingIndent': { description: 'One line.' },
    'files.long': { description: long },
  }, declared, {
    'git.path': { description: '%config.path%', enum: [1], enumDescriptions: ['Plain'] }, 'git.cloud': { description: '%cloud%' },
  }, { 'config.path': { message: 'The path', comment: [] }, cloud: 'Asks VS Code' }));
  assert.deepEqual(table, {
    modules: ['vs/more', 'vs/files', 'vscode.git'],
    settings: {
      'files.long': [[[0, 'one'], '\n- ', '`${path}`: ', [0, 'path'], '\n- ', [0, 'cwd'], '\n\n', 'More'], []],
      'files.save': [[[1, 'save', '`#files.delay#`', 'never']], [['off', [[1, 'off']]]]],
      'git.path': [[[2, 'config.path']], []],
    },
  });
});

const write = (pack, contents) => writeFileSync(pack, '\uFEFF' + JSON.stringify({ version: '1.0.0', contents }));

test('bundled modules of Code OSS find their texts by name', async t => {
  const p = project(t), pack = join(p.dir, 'main.i18n.json'), outfile = join(p.dir, 'bundle.mjs');
  write(pack, {
    'vs/base/common/date': { 'date.fromNow.hours.plural.ago': 'il y a {0} h', 'date.fromNow.now': 7 },
    'vs/platform/action/common/actionCommonCategories': { view: 'Affichage' },
  });
  await build({
    stdin: { contents: `export { fromNow } from 'vs/base/common/date.js';
      export { Categories } from 'vs/platform/action/common/actionCommonCategories.js';`, resolveDir: '.' },
    bundle: true, outfile, platform: 'node', format: 'esm', alias: { vs: resolve(source, 'src/vs') },
    plugins: [{ name: 'words', setup: build => useWords(build, resolve(source, 'src')) }],
  });
  process.env.CODE_GPUI_LANGUAGE_FILE = pack;
  t.after(() => delete process.env.CODE_GPUI_LANGUAGE_FILE);
  const { fromNow, Categories } = await import(pathToFileURL(outfile));
  const ago = seconds => fromNow(Date.now() - seconds * 1000, true);
  assert.deepEqual([ago(0), ago(3 * 3600), ago(3 * 86400)], ['now', 'il y a 3 h', '3 days ago']);
  assert.deepEqual([Categories.View, Categories.Help],
    [{ value: 'Affichage', original: 'View' }, { value: 'Help', original: 'Help' }]);
});

test('questions of the host are in the language of the pack', async t => {
  const p = project(t), pack = join(p.dir, 'main.i18n.json');
  write(pack, { 'vs/workbench/contrib/url/browser/url.contribution': { urlToOpen: 'URL à ouvrir' } });
  p.env = { CODE_GPUI_LOCALE: 'fr', CODE_GPUI_LANGUAGE_FILE: pack };
  const h = await launch(t, p);
  h.command('workbench.action.url.openUrl');
  const input = await h.next('pick');
  assert.equal(input.options.prompt, 'URL à ouvrir');
  h.result(input, undefined, false);
  await h.stop();
});

for (const [name, text] of [['missing', undefined], ['broken', '{'], ['without texts', '{"contents":[]}']]) {
  test('a pack that is ' + name + ' leaves the texts in English', async t => {
    const p = project(t), pack = join(p.dir, 'main.i18n.json');
    if (text) writeFileSync(pack, text);
    p.env = { CODE_GPUI_LANGUAGE_FILE: pack };
    const h = await launch(t, p);
    h.command('workbench.action.url.openUrl');
    const input = await h.next('pick');
    assert.equal(input.options.prompt, 'URL to open');
    h.result(input, undefined, false);
    await h.stop();
  });
}
