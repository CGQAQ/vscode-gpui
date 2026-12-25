import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { bundled, casesFile, rulesFile, text } from '../language-rules.mjs';
import { languageRules } from '../src/language-rules.mjs';
import { launch, project } from './helpers.mjs';

test('the bundled rules are those of the pinned Code OSS release', () => {
  const files = text(bundled());
  const read = path => readFileSync(path, 'utf8').replaceAll('\r\n', '\n');
  assert.equal(read(rulesFile), files.rules, 'run `npm run rules --prefix host`');
  assert.equal(read(casesFile), files.cases, 'run `npm run rules --prefix host`');
});

test('a configuration becomes compact rules and drops what cannot be followed', () => {
  assert.equal(languageRules(undefined), undefined);
  assert.equal(languageRules({ comments: { lineComment: '#' }, autoClosingPairs: 'x' }), undefined);
  assert.deepEqual(languageRules({
    autoClosingPairs: [['(', ')'], ['', ')'], ['a', 1], null, { open: '{', close: '}', notIn: ['comment'] }],
    surroundingPairs: [], autoCloseBefore: '',
    indentationRules: { increaseIndentPattern: 'a' },
    onEnterRules: [{ beforeText: 'a' }, { beforeText: { pattern: 'a', flags: 'gi' }, action: { indentAction: 2, removeText: -1 } }],
  }), { pairs: [['(', ')'], ['{', '}', 'comment']], surround: [], before: '', enter: [{ before: ['a', 'i'], action: 'indentOutdent' }] });
  assert.deepEqual(languageRules({ colorizedBracketPairs: [['<', '>'], ['(', 1], 'x', ['', '']] }), { colored: [['<', '>']] });
  const doc = { scope: 'comment', open: '/**', lineStart: ' * ', close: ' */' };
  assert.deepEqual(languageRules({ __electricCharacterSupport: { docComment: doc } }), { doc: ['/**', ' */'] });
  assert.equal(languageRules({ __electricCharacterSupport: { docComment: { ...doc, close: undefined } } }), undefined);
  // An empty list turns the colors off, which is not the same as no list.
  assert.deepEqual(languageRules({ colorizedBracketPairs: [] }), { colored: [] });
});

test('older and unusual rules are followed as in VS Code', () => {
  assert.deepEqual(languageRules({
    __electricCharacterSupport: { docComment: { open: '/**', close: ' */' } },
    autoClosingPairs: [{ open: '{', close: '}' }], surroundingPairs: [['<', ''], { open: '«', close: '' }, { open: '(', close: ')' }, ['', '>']],
  }), { pairs: [['{', '}']], doc: ['/**', ' */'], surround: [['<', ''], ['«', ''], ['(', ')']] });
});

test('native receives declared rules at startup and later ones by key', async t => {
  const h = await launch(t, project(t), resolve('test/language-rules-fixture'));
  const languageId = 'gpui-rules';
  const declared = {
    brackets: [['begin', 'end'], ['<<', '>>']],
    pairs: [['(', ')'], ['<<', '>>', 'string comment'], ['!', '!', '', 'x']],
    surround: [['*', '*'], ['(', ')']],
    before: ') ',
    indent: { increase: '^.*\\bopen$', decrease: ['^\\s*CLOSE\\b', 'i'] },
    enter: [{ before: '^\\s*>> .+$', action: 'none', append: '>> ' }],
  };
  assert.deepEqual(h.ready.rules, { [languageId]: declared });
  const change = async (name, expected, language) => {
    h.send({ type: 'command', id: 'test.languageRules', args: language ? [name, language] : [name] });
    assert.deepEqual(await h.next('languageRules'), { type: 'languageRules', languageId: language ?? languageId, ...expected && { rules: expected } });
    assert.equal(await h.message(), name);
  };
  const pairs = [['[', ']', 'string']];
  await change('pairs', { ...declared, pairs });
  const enter = [{ before: ['^\\s*- .+$', 'u'], after: '^$', previous: ['^#', 'i'], action: 'outdent', append: '- ', remove: 2 }];
  await change('enter', { ...declared, pairs, enter });
  await change('pairs', { ...declared, enter });
  await change('enter', declared);
  await change('words', { ...declared, word: '\\w+' });
  const indent = { increase: ':$', decrease: '^\\s*stop', next: '^\\s*if', ignore: '^#' };
  await change('indent', { indent }, 'plaintext');
  await change('brackets', { indent, brackets: [['{', '}']] }, 'plaintext');
  await change('indent', { brackets: [['{', '}']] }, 'plaintext');
  await change('brackets', undefined, 'plaintext');
  await h.stop();
});
