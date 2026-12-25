import assert from 'node:assert/strict';
import test from 'node:test';
import { same, terms, written } from '../protocol/terms.mjs';

test('conditions that ask for the same are the same', () => {
  assert.deepEqual(terms('a && (b || !c)'), [['a', 'b'], ['a', '!c']]);
  assert.equal(same('b || a'), same('a || b || a && c'));
  assert.equal(written(terms('a && b || a && c')), 'a && (b || c)');
});

test('a bracket can be negated', () => {
  assert.equal(same('!(a && b)'), same('!a || !b'));
  assert.equal(same("!(a || b == 'c')"), same("!a && b != 'c'"));
  assert.equal(same('!(!(a =~ /b/))'), same('a =~ /b/'));
  const text = 'a && !(b =~ /^c:/)';
  assert.equal(written(terms(text)), text);
  // The gallery is always there.
  assert.deepEqual([terms('!(hasGallery && isWeb)'), terms('!(hasGallery)')], [[[]], []]);
});
