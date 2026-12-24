import assert from 'node:assert/strict';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

function extension(p, name, extra, messages) {
  const root = join(p.dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name, publisher: 'sample', version: '1.0.0', engines: { vscode: '*' }, ...extra,
  }));
  if (messages) writeFileSync(join(root, 'package.nls.json'), JSON.stringify(messages));
  return root;
}

test('the list of extensions carries descriptions and categories, and names the built-in ones apart', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_BUILTIN_CSS: '1', CODE_GPUI_BUILTIN_EMMET: '1', CODE_GPUI_DISABLED_EXTENSIONS: '["sample.off"]' };
  const h = await launch(t, p,
    extension(p, 'one', { displayName: '%name%', description: '%about%', categories: ['Themes', 7, 'Other'] },
      { name: 'One', about: 'Paints lines' }),
    extension(p, 'two', { description: 5, categories: 'Themes' }),
    extension(p, 'off', { description: 'Not loaded', categories: ['Linters'] }));
  const about = list => list.map(e => [e.id, e.name, e.description, e.categories]);
  assert.deepEqual(about(h.ready.extensions), [
    ['sample.one', 'One', 'Paints lines', ['Themes', 'Other']],
    ['sample.two', 'two', '', ['Themes']],
  ]);
  assert.deepEqual(about(h.ready.inactive), [['sample.off', 'off', 'Not loaded', ['Linters']]]);
  assert.deepEqual(h.ready.builtins.map(e => e.id).sort(), ['gpui.css-language-features', 'vscode.emmet']);
  for (const builtin of h.ready.builtins) {
    assert.ok(existsSync(join(builtin.path, 'package.json')), builtin.path);
    assert.ok(builtin.description && builtin.commands.length === 0, builtin.id);
  }
  await h.stop();
});

test('an extension says which tables its page has', async t => {
  const p = project(t);
  const h = await launch(t, p,
    extension(p, 'one', { contributes: { commands: [{ command: 'one.run', title: 'Run' }], themes: [], configuration: { properties: {} } },
      activationEvents: ['onLanguage:c'] }),
    extension(p, 'two', { activationEvents: [] }));
  assert.deepEqual(h.ready.extensions.map(e => e.contributes), [['commands', 'configuration', 'activationEvents'], []]);
  await h.stop();
});
