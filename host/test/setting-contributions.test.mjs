import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { collectSettings } from '../src/setting-contributions.mjs';

function fixture() {
  const read = name => JSON.parse(readFileSync(new URL('./setting-ui-fixture/' + name, import.meta.url)));
  const description = read('package.json');
  const labels = read('package.nls.json');
  const label = text => labels[text.replaceAll('%', '')] ?? text;
  const defaults = Object.assign({}, ...description.contributes.configuration.map(group =>
    Object.fromEntries(Object.entries(group.properties).map(([key, schema]) => [key, schema.default]))));
  return { description, label, defaults, info: { id: 'fixture.setting-ui', name: 'Fixture' } };
}

test('localized labels, bounds and inherited or overridden scopes reach the editor', () => {
  const item = fixture();
  const settings = collectSettings([item], item.defaults);
  assert.equal(settings.length, 8);
  const [width, units, visible, caption, opacity, colors, layout, note] = settings;
  assert.equal(width.help, 'Width of the editor ruler.');
  assert.equal(width.title, 'Measurements');
  assert.equal(width.default, 4);
  assert.equal(width.scope, 'language-overridable');
  assert.equal(width.maximum, 12);
  assert.equal(units.labels[0], 'Pixels');
  assert.equal(units.descriptions[1], 'Use relative units');
  assert.equal(visible.scope, 'resource');
  assert.deepEqual(visible.choices, [true, false]);
  assert.equal(caption.scope, 'window');
  assert.equal(caption.minLength, 1);
  assert.equal(opacity.scope, 'machine');
  assert.equal(colors.kind, 'array');
  assert.deepEqual(colors.default, ['green']);
  assert.equal(colors.collection.entry.maxLength, 8);
  assert.equal(colors.collection.maxCount, 3);
  assert.equal(colors.collection.unique, true);
  assert.equal(layout.kind, 'object');
  assert.deepEqual(layout.collection.required, ['mode']);
  assert.equal(layout.collection.fields[0].labels[0], 'Pixels');
  assert.equal(layout.collection.fields[1].minimum, 1);
  assert.deepEqual(layout.collection.fields[2].choices, [true, false]);
  assert.equal(layout.collection.entry, undefined);
  assert.equal(note.multiline, true);
});

test('typed dictionaries and lists carry enum choices and count limits', () => {
  const item = fixture();
  item.description.contributes.configuration = { properties: {
    'demo.list': { type: 'array', items: { enum: ['flat', 'deep'], enumDescriptions: ['Flat', 'Deep'] }, minItems: 1 },
    'demo.map': { type: 'object', additionalProperties: { type: 'number', minimum: 0 }, maxProperties: 8 },
  } };
  const [list, map] = collectSettings([item], { 'demo.list': ['flat'], 'demo.map': { hello: 3 } });
  assert.deepEqual(list.collection.entry.choices, ['flat', 'deep']);
  assert.equal(list.collection.entry.descriptions[1], 'Deep');
  assert.equal(list.collection.minCount, 1);
  assert.equal(map.collection.entry.minimum, 0);
  assert.equal(map.collection.maxCount, 8);
  assert.deepEqual(map.default, { hello: 3 });
});

test('malformed numeric bounds do not prevent loading sibling settings', () => {
  const item = fixture();
  item.description.contributes.configuration = { properties: {
    'demo.invalid': { type: 'array', items: { type: 'number', minimum: { toString: null }, maximum: 1 } },
    'demo.valid': { type: 'boolean' },
  } };
  const [bad, good] = collectSettings([item], {});
  assert.equal(bad.kind, 'json');
  assert.equal(good.kind, 'boolean');
});

test('private, unknown and invalid fields never reach the graphical editor', () => {
  const item = fixture();
  const string = { type: 'string' };
  const map = { type: 'object', additionalProperties: string };
  const cases = [
    ...['api_key', 'access-token', 'password', 'constructor', 'proxy.headers', 'clientSecret'].map(key =>
      [{ type: 'object', properties: { [key]: string } }, { [key]: 'PRIVATE' }]),
    ...[{ secret: true }, { sensitive: true }, { format: 'password' }, { writeOnly: true }, { included: false }].map(tags =>
      [{ type: 'array', items: { ...string, ...tags } }, ['PRIVATE']]),
    [map, { api_key: 'PRIVATE' }], [map, { foo: [] }],
    [{ type: 'object', properties: { known: string } }, { unexpected: 'PRIVATE' }],
    [{ ...map, patternProperties: { '.+': string } }, { foo: 'PRIVATE' }],
    [{ ...map, maxProperties: -1 }], [{ type: 'array', items: { type: 'object' } }],
    [{ type: 'array', items: { enum: [1, 'PRIVATE'] } }],
    [{ type: 'array', items: { ...string, pattern: '(?!x).*' } }, ['PRIVATE']],
    [{ type: 'array', items: string }, ['x'.repeat(33000)]],
  ];
  for (const [schema, value] of cases) {
    item.description.contributes.configuration = { properties: { 'demo.value': schema } };
    const [setting] = collectSettings([item], { 'demo.value': value });
    assert.equal(setting.kind, 'json');
    assert.equal(setting.collection, undefined);
    assert.equal(setting.default, undefined);
    assert.doesNotMatch(JSON.stringify(setting), /PRIVATE/);
  }
});

test('sensitive, invalid and unsupported settings stay out of ordinary input controls', () => {
  const item = fixture();
  const properties = Object.fromEntries(['fixture.password', 'http.proxyKerberosAllowedProxies',
    'security.workspace.trust.enabled', '__proto__.x', 'bad[name]', 'fixture.apiKey', 'fixture.valid']
    .map(key => [key, { type: 'string' }]));
  properties['fixture.regex'] = { type: 'string', pattern: '(?=.+)' };
  properties['fixture.valid'].description = 'a'.repeat(5000);
  properties['fixture.oversized'] = { type: 'string', enum: ['x'.repeat(100000)] };
  item.description.contributes.configuration = { properties };
  const settings = collectSettings([item], {});
  assert.deepEqual(settings.map(item => [item.key, item.kind]), [['fixture.valid', 'string'], ['fixture.regex', 'json']]);
  assert.equal(settings[0].help.length, 1024);
});

test('patterns, limits, longer texts, an order and keywords reach the editor', () => {
  const item = fixture();
  item.description.contributes.configuration = { properties: {
    'demo.path': { type: 'string', pattern: '^/', patternErrorMessage: 'Start with a slash.', order: 2, keywords: ['folder', 3] },
    'demo.color': { type: 'string', format: 'color-hex', order: 1 },
    'demo.part': { type: 'number', exclusiveMinimum: 0, exclusiveMaximum: 1, multipleOf: 0.1 },
    'demo.text': { type: 'string', editPresentation: 'multilineText', scope: 'hypothetical' },
  } };
  const [path, color, part, text] = collectSettings([item], { 'demo.text': 'a\nb' });
  assert.deepEqual([path.kind, path.pattern, path.patternError, path.order, path.keywords], ['string', '^/', 'Start with a slash.', 2, ['folder']]);
  assert.match(color.patternError, /#RRGGBB/);
  assert.ok(new RegExp(color.pattern).test('#12ab') && !new RegExp(color.pattern).test('#12abc'));
  assert.deepEqual([part.above, part.below, part.multipleOf], [0, 1, 0.1]);
  assert.deepEqual([text.multiline, text.default, text.scope], [true, 'a\nb', 'window']);
  // The first extension that has a name keeps it.
  assert.equal(collectSettings([item, { ...item, info: { id: 'other', name: 'Other' } }], {}).length, 4);
});

test('replaced settings say so, and keys can have a slash', () => {
  const item = fixture();
  item.description.contributes.configuration = { properties: {
    'js/ts.demo.enabled': { type: 'boolean', description: 'Turns it on.' },
    'demo.enable': { type: 'boolean', description: 'Turns it on.', markdownDeprecationMessage: 'Use `#js/ts.demo.enabled#`.' },
    'demo./bad': { type: 'boolean' },
  } };
  const [current, old, ...others] = collectSettings([item], {});
  assert.deepEqual(others, []);
  assert.deepEqual([current.key, current.help, current.deprecated], ['js/ts.demo.enabled', 'Turns it on.', undefined]);
  assert.deepEqual([old.key, old.help, old.deprecated], ['demo.enable', 'Use js/ts.demo.enabled. Turns it on.', true]);
});
