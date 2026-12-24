import assert from 'node:assert/strict';
import { cpSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, fsPath, launch, project } from './helpers.mjs';

const fixture = fsPath(resolve('test/localization-fixture'));
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const write = (path, value) => writeFileSync(path, JSON.stringify(value));
const french = read(join(fixture, 'i18n/bundle.l10n.fr.json'));
const fallback = {
  welcome: 'Welcome, Ada!', named: 'Open café.txt', noted: 'Save', missing: 'Missing 42',
  bundle: null, uri: null,
};
const translated = {
  welcome: 'Bienvenue, Ada !', named: 'Ouvrir café.txt', noted: 'Enregistrer', missing: 'Missing 42',
  bundle: french,
};

function workspace(t, locale = 'fr') {
  const p = project(t);
  p.env = { CODE_GPUI_LOCALE: locale, LC_ALL: undefined, LC_MESSAGES: undefined, LANG: 'de_DE.UTF-8' };
  return p;
}

function extension(p, name, overrides = {}) {
  const root = join(p.dir, name);
  cpSync(fixture, root, { recursive: true });
  const file = join(root, 'package.json');
  const manifest = read(file);
  manifest.contributes.commands[0].command = 'gpui.' + name + '.inspect';
  write(file, { ...manifest, name, ...overrides });
  return root;
}

function inspect(h, name = 'localization') {
  h.command('gpui.' + name + '.inspect');
  return h.message();
}

test('extension bundles initialize before activation, format messages and expose their URI and contents', async t => {
  const p = workspace(t);
  const h = await launch(t, p, fixture);
  assert.deepEqual(await inspect(h), {
    language: 'fr', ...translated, uri: fileUri(join(fixture, 'i18n/bundle.l10n.fr.json')),
  });
  const [info] = h.ready.extensions;
  assert.equal(info.name, 'Localization test');
  assert.equal(info.commands[0].title, 'Exemple: Inspecter');
  await h.stop();
});

test('a language pack also translates the labels of extensions', async t => {
  const pack = fsPath(resolve('test/language-pack-fixture'));
  // The country has no texts of its own.
  const h = await launch(t, workspace(t, 'fr-CH'), pack, fixture);
  const label = h => h.ready.extensions.find(ext => ext.id === 'gpui.localization').commands[0].title;
  assert.equal(label(h), 'Démo: Examiner');
  await h.stop();
  const p = workspace(t);
  p.env.CODE_GPUI_DISABLED_EXTENSIONS = JSON.stringify(['gpui.language-pack']);
  const off = await launch(t, p, pack, fixture);
  assert.equal(label(off), 'Exemple: Inspecter');
  await off.stop();
});

test('regional bundles take precedence, and browser extensions fall back to the base language independently', async t => {
  const p = workspace(t, 'fr_CA');
  const desktop = extension(p, 'desktop');
  const browser = extension(p, 'browser', { main: undefined, browser: './extension.cjs' });
  const regional = { 'Welcome, {0}!': 'Allô, {0} !' };
  const exact = join(desktop, 'i18n/bundle.l10n.fr-ca.json');
  writeFileSync(exact, '\uFEFF' + JSON.stringify(regional));
  const h = await launch(t, p, desktop, browser);
  assert.deepEqual(await inspect(h, 'desktop'), {
    language: 'fr-ca', ...fallback, welcome: 'Allô, Ada !', uri: fileUri(exact), bundle: regional,
  });
  // The pinned extension host caches the requested URI, even if the file
  // service reads a base-language translation on its behalf.
  assert.deepEqual(await inspect(h, 'browser'), {
    language: 'fr-ca', ...translated, uri: fileUri(join(browser, 'i18n/bundle.l10n.fr-ca.json')),
  });
  assert.equal((await inspect(h, 'desktop')).welcome, 'Allô, Ada !');
  await h.stop();
});

test('LANG supplies the locale when the app has no override', async t => {
  const p = workspace(t);
  p.env.CODE_GPUI_LOCALE = undefined;
  p.env.LANG = 'fr_FR.UTF-8';
  const h = await launch(t, p, fixture);
  assert.deepEqual(await inspect(h), {
    language: 'fr-fr', ...translated, uri: fileUri(join(fixture, 'i18n/bundle.l10n.fr-fr.json')),
  });
  await h.stop();
});

for (const locale of ['en-US', '../../fr']) {
  test('English and invalid overrides skip bundles for ' + locale, async t => {
    const p = workspace(t, locale);
    const root = extension(p, 'localization');
    write(join(root, 'i18n/bundle.l10n.en.json'), french);
    const h = await launch(t, p, root);
    assert.deepEqual(await inspect(h), { language: 'en', ...fallback });
    assert.equal(h.ready.extensions[0].commands[0].title, 'Demo: Inspect');
    await h.stop();
  });
}

test('missing, malformed, oversized or non-flat bundles leave each extension usable', async t => {
  const p = workspace(t);
  const roots = [extension(p, 'absent', { l10n: './empty' }), extension(p, 'undeclared', { l10n: undefined })];
  for (const [name, value] of [
    ['syntax', '{'], ['array', '["wrong"]'], ['nested', JSON.stringify({ ...french, other: { message: 'invalid' } })],
    ['encoding', Buffer.from([123, 34, 97, 34, 58, 34, 255, 34, 125])],
    ['oversized', JSON.stringify({ key: 'a'.repeat(2 * 1024 * 1024) })],
  ]) {
    const root = extension(p, name);
    writeFileSync(join(root, 'i18n/bundle.l10n.fr.json'), value);
    roots.push(root);
  }
  const h = await launch(t, p, ...roots);
  assert.equal(h.ready.extensions.length, roots.length);
  for (const info of h.ready.extensions) {
    assert.deepEqual(await inspect(h, info.id.slice('gpui.'.length)), { language: 'fr', ...fallback }, info.id);
  }
  await h.stop();
});

test('an extension cannot use another installed extension’s bundle via a path or escaping symlink', async t => {
  const p = workspace(t);
  const source = extension(p, 'source');
  const target = join(source, 'i18n');
  const roots = [
    extension(p, 'relative', { l10n: '../source/i18n' }),
    extension(p, 'absolute', { l10n: target }),
    extension(p, 'uri', { l10n: fileUri(target) }),
    extension(p, 'object', { l10n: { path: 'i18n' } }),
  ];
  const directory = extension(p, 'directory', { l10n: './link' });
  symlinkSync(target, join(directory, 'link'), 'junction');
  roots.push(directory);
  if (process.platform !== 'win32') {
    const file = extension(p, 'file', { l10n: './linked' });
    mkdirSync(join(file, 'linked'));
    symlinkSync(join(target, 'bundle.l10n.fr.json'), join(file, 'linked/bundle.l10n.fr.json'));
    roots.push(file);
  }
  const h = await launch(t, p, source, ...roots);
  assert.equal((await inspect(h, 'source')).welcome, translated.welcome);
  assert.equal(h.ready.extensions.length, roots.length + 1);
  for (const info of h.ready.extensions.filter(ext => ext.id !== 'gpui.source')) {
    assert.deepEqual(await inspect(h, info.id.slice('gpui.'.length)), { language: 'fr', ...fallback }, info.id);
  }
  await h.stop();
});

async function emmetPrompt(t, { escape = false, disabled = false } = {}) {
  const p = workspace(t);
  p.env.CODE_GPUI_BUILTIN_EMMET = '1';
  if (disabled) p.env.CODE_GPUI_DISABLED_EXTENSIONS = JSON.stringify(['gpui.french-pack']);
  const pack = join(p.dir, 'french-pack');
  const path = escape ? '../emmet.json' : './translations/emmet.json';
  mkdirSync(join(pack, 'translations'), { recursive: true });
  write(join(pack, 'package.json'), {
    publisher: 'gpui', name: 'french-pack', version: '1.0.0', engines: { vscode: '^1.150.0' },
    contributes: { localizations: [{
      languageId: 'fr', languageName: 'French', localizedLanguageName: 'Français',
      translations: [{ id: 'vscode.emmet', path }],
    }] },
  });
  write(join(pack, path), {
    contents: { package: { name: 'Emmet' }, bundle: { 'Enter Abbreviation': 'Saisir une abréviation' } },
  });
  const h = await launch(t, p, pack);
  h.send({
    type: 'document', path: join(p.root, 'page.html'), version: 1, languageId: 'html', explicitLanguage: true,
    text: 'before selected after', active: true, dirty: true,
    anchor: { line: 0, character: 7 }, activePosition: { line: 0, character: 15 },
  });
  h.command('editor.emmet.action.wrapWithAbbreviation');
  const pick = await h.next('pick');
  h.result(pick, null);
  await h.stop();
  return pick.options.prompt;
}

test('a local language pack translates the built-in Emmet input prompt', async t => {
  assert.equal(await emmetPrompt(t), 'Saisir une abréviation');
});

test('disabled packs and translation paths outside their pack fall back to English', async t => {
  assert.equal(await emmetPrompt(t, { disabled: true }), 'Enter Abbreviation');
  assert.equal(await emmetPrompt(t, { escape: true }), 'Enter Abbreviation');
});
