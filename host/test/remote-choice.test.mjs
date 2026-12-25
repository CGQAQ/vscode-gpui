// On which side extensions run while the folder is on another computer.
import assert from 'node:assert/strict';
import test from 'node:test';
import { choose, isBoth, sideOf } from '../src/remote/choice.mjs';

const item = (id, more, far = false) => {
  const [publisher, name] = id.split('.');
  return { info: { id }, label: text => text, far, description: { publisher, name, version: '1.0.0', main: './main.js', ...more } };
};
const far = (id, more) => item(id, more, true);
const trusted = { capabilities: { untrustedWorkspaces: { supported: true } } };
const ui = { extensionKind: ['ui'] };

function sides(items, more) {
  const found = choose(items, { authority: 'test+box', trusted: true, ...more });
  return Object.fromEntries([...found].map(([id, { item, off, by, text }]) =>
    [id, [off ?? (item.far ? 'there' : 'here'), by, text].filter(Boolean).join(' ')]));
}

test('an extension runs where it wants to, if it is installed there', () => {
  assert.deepEqual(sides([
    item('a.here'), far('a.there'), item('a.Both'), far('a.both'),
    item('a.face', ui), far('a.face-there', ui), item('a.either', { extensionKind: ['ui', 'workspace'] }), far('a.either', { extensionKind: ['ui', 'workspace'] }),
    item('a.first-there', { extensionKind: ['workspace', 'ui'] }), item('a.web', { main: undefined, browser: './web.js' }),
  ]), { 'a.here': 'remote', 'a.there': 'there', 'a.both': 'there', 'a.face': 'here', 'a.face-there': 'local', 'a.either': 'here',
    'a.first-there': 'here', 'a.web': 'here' });
});

test('themes and the like need no place', () => {
  const theme = { main: undefined };
  assert.deepEqual(sides([item('a.theme', theme), far('a.theme', theme), far('a.other', theme)], { trusted: false }), { 'a.theme': 'here', 'a.other': 'there' });
});

test('the user knows better', () => {
  const kinds = { 'A.one': 'ui', 'a.two': ['workspace'], 'a.three': ['ui', 'workspace'] };
  assert.deepEqual(sides([item('a.one'), far('a.one'), item('a.two', ui), item('a.three'), far('a.three')], { kinds }),
    { 'a.one': 'here', 'a.two': 'remote', 'a.three': 'here' });
});

test('what finds the other computer runs here, before anybody trusts the folder', () => {
  const resolver = { activationEvents: ['onResolveRemoteAuthority:test'], extensionDependencies: ['a.Helper', 'a.gone'] };
  const items = [item('a.resolver', resolver), item('a.helper', { extensionDependencies: ['a.deep'] }), far('a.helper'), item('a.deep'),
    item('a.other', { activationEvents: ['onResolveRemoteAuthority:testing'] })];
  assert.deepEqual(sides(items, { trusted: false }), { 'a.resolver': 'here', 'a.helper': 'here', 'a.deep': 'here', 'a.other': 'remote' });
  assert.deepEqual(sides(items, { trusted: false, authority: 'testing+a@test+box' }),
    { 'a.resolver': 'here', 'a.helper': 'here', 'a.deep': 'here', 'a.other': 'here' });
});

test('the others wait until the user trusts the folder', () => {
  const limited = { capabilities: { untrustedWorkspaces: { supported: 'limited', description: 'Not all.' } } };
  const items = [far('a.any', trusted), far('a.none'), far('a.some', limited), item('a.face', { ...ui, ...trusted }), item('a.shy', ui),
    far('a.needs', { ...trusted, extensionDependencies: ['a.none'] }), far('a.chain', { ...trusted, extensionDependencies: ['A.needs'] })];
  assert.deepEqual(sides(items, { trusted: false }), { 'a.any': 'there', 'a.none': 'trust', 'a.some': 'there Not all.', 'a.face': 'here', 'a.shy': 'trust',
    'a.needs': 'dependency a.none', 'a.chain': 'dependency a.needs' });
  assert.equal(sides(items, { trusted: false, support: { 'a.none': { supported: true } } })['a.chain'], 'there');
  assert.equal(sides(items)['a.chain'], 'there');
});

test('an extension can need one of the other side', () => {
  assert.deepEqual(sides([item('a.face', { ...ui, extensionDependencies: ['a.server'] }), far('a.server'), far('a.lost', { extensionDependencies: ['a.gone'] })]),
    { 'a.face': 'here', 'a.server': 'there', 'a.lost': 'dependency a.gone' });
});

test('a new extension goes to the side where it belongs', () => {
  const contributes = name => ({ contributes: { [name]: [{}] } });
  for (const manifest of [{}, contributes('themes'), { main: 'x', extensionKind: ['ui', 'workspace'] }, { extensionKind: 'ui', extensionPack: ['a.b'] }])
    assert.equal(sideOf(manifest), 'here', JSON.stringify(manifest));
  for (const manifest of [{ main: 'x' }, { browser: 'x' }, contributes('debuggers'), contributes('jsonValidation'), { extensionPack: ['a.b'] }, { extensionDependencies: ['a.b'] },
    { extensionKind: ['workspace', 'ui'] }]) assert.equal(sideOf(manifest), 'there', JSON.stringify(manifest));
  // The user knows better.
  assert.equal(sideOf({ main: 'x' }, ['ui']), 'here');
  assert.equal(sideOf({ main: 'x', extensionKind: ['ui'] }, 'workspace'), 'there');
  assert.ok(isBoth(contributes('localizations')) && !isBoth({}));
});
