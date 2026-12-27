import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const text = 'let "😀" <42> /* block\nTODO more */';

function inspector(h, fields) {
  let session = 0;
  return async (line, character) => {
    h.send({ type: 'inspectTokens', session: ++session, version: 1, line, character, ...fields });
    const { type, session: reply, ...info } = await h.next('tokenInfo');
    assert.equal(reply, session);
    return info;
  };
}

function open(h, p, languageId, source) {
  const path = resolve(p.root, 'tokens.js');
  h.send({ type: 'document', languageId, path, active: true, explicitLanguage: true, text: source, version: 1, dirty: true });
  return { path, language: languageId };
}

test('the token inspector names scopes, the rule of the theme and the shown color', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/grammar-fixture'), resolve('test/scope-theme-fixture'));
  const at = inspector(h, open(h, p, 'quartz', text));
  assert.deepEqual(await at(0, 1), { color: '@tm/0/#C586C0',
    grammar: { scopes: ['source.quartz', 'keyword.control.quartz'], start: 0, end: 3, kind: 0 } });
  const { items: [theme] } = await h.next('themes');
  h.send({ type: 'colorTheme', id: theme.id, kind: theme.kind });
  const string = await at(0, 6);
  assert.deepEqual([string.color, string.grammar.kind, string.grammar.scopes],
    ['@tm/0/#FF55DD', 2, ['source.quartz', 'string.quoted.quartz']]);
  assert.deepEqual(string.grammar.rule, { scope: 'source.quartz string.quoted', settings: { foreground: '#ff55dd' } });
  // The state of the first line decides what the second one is.
  const comment = (await at(1, 6)).grammar;
  assert.deepEqual([comment.start, comment.end, comment.kind], [4, 10, 1]);
  assert.equal((await at(9, 0)).grammar, undefined);
  await h.stop();
});

test('the token inspector knows grammars that color nothing, and text without a file', async t => {
  const p = project(t);
  const h = await launch(t, p);
  const known = await inspector(h, { language: 'javascript', source: 'const a = "b";' })(0, 11);
  assert.equal(known.grammar.kind, 2);
  assert.equal(known.grammar.scopes[0], 'source.js');
  assert.equal(known.grammar.rule, undefined);
  assert.deepEqual(await inspector(h, { language: 'plaintext', source: 'const' })(0, 1), {});
  await h.stop();
});

test('the token inspector names the type and the modifiers of a semantic token', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/semantic-fixture'));
  const at = inspector(h, open(h, p, 'javascript', 'const value = scale(42);\n'));
  await h.next('refreshSemanticTokens');
  await h.next('refreshSemanticTokens');
  const { color, semantic } = await at(0, 7);
  // The theme's color for strings.
  assert.equal(color, '@tm/0/#A5D6FF');
  assert.deepEqual(semantic, { start: 6, end: 11, kind: 'string', modifiers: ['readonly'] });
  assert.equal((await at(0, 1)).semantic, undefined);
  await h.stop();
});

test('a log says what a grammar looks for until it is stopped', async t => {
  const p = project(t);
  const h = await launch(t, p, resolve('test/grammar-fixture'));
  const fields = open(h, p, 'quartz', text);
  const path = join(p.dir, 'grammar.log');
  h.send({ type: 'grammarLog', path });
  await inspector(h, fields)(0, 1);
  const written = readFileSync(path, 'utf8');
  assert.match(written, /^- searchOnigRegExp: \\blet\\b$/m);
  assert.match(written, /^\|- matched after /m);
  h.send({ type: 'grammarLog' });
  const other = await inspector(h, fields)(0, 7);
  assert.equal(other.grammar.kind, 2);
  // Until then, the colors of the text could add more.
  const stopped = readFileSync(path, 'utf8');
  assert.ok(stopped.startsWith(written));
  await inspector(h, fields)(0, 1);
  assert.equal(readFileSync(path, 'utf8'), stopped);
  assert.ok(!existsSync(join(p.dir, 'undefined')));
  await h.stop();
});

test('context keys and the names of stored values are there for a look, values of memories are not', async t => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'keeper', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `const v = require('vscode');
    exports.activate = async context => {
      await context.globalState.update('name', 'private');
      await context.workspaceState.update('list', [1, 2]);
      await v.commands.executeCommand('setContext', 'keeper.ready', 'yes');
      await v.window.showInformationMessage('true');
    };`);
  const h = await launch(t, p, p.dir);
  await h.message();
  h.send({ type: 'contextKeys' });
  assert.equal((await h.next('contextKeys')).values['keeper.ready'], 'yes');
  h.send({ type: 'storedKeys' });
  const { items } = await h.next('storedKeys');
  assert.deepEqual(items.map(({ id, shared, keys }) => [id, shared, keys]),
    [['local.keeper', true, [['name', 9]]], ['local.keeper', false, [['list', 5]]]]);
  assert.ok(items.every(({ path, bytes }) => path && bytes));
  assert.doesNotMatch(JSON.stringify(items), /private/);
  await h.stop();
});
