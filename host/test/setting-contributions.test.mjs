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
  assert.equal(settings.length, 6);
  const [width, units, visible, caption, opacity, colors] = settings;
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
  assert.equal(colors.kind, 'json');
  assert.equal(colors.default, undefined);
});

test('sensitive, invalid and unsupported settings stay out of ordinary input controls', () => {
  const item = fixture();
  const properties = Object.fromEntries(['fixture.password', 'http.proxyKerberosAllowedProxies',
    'security.workspace.trust.enabled', '__proto__.x', 'bad[name]', 'fixture.apiKey', 'fixture.valid']
    .map(key => [key, { type: 'string' }]));
  properties['fixture.regex'] = { type: 'string', pattern: '.+' };
  properties['fixture.future'] = { type: 'string', scope: 'hypothetical' };
  properties['fixture.valid'].description = 'a'.repeat(5000);
  properties['fixture.oversized'] = { type: 'string', enum: ['x'.repeat(100000)] };
  item.description.contributes.configuration = { properties };
  const settings = collectSettings([item], {});
  assert.deepEqual(settings.map(item => [item.key, item.kind]), [['fixture.valid', 'string'], ['fixture.regex', 'json']]);
  assert.equal(settings[0].help.length, 1024);
});
