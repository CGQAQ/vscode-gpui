import assert from 'node:assert/strict';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

function extension(p, name, dependencies = []) {
  const root = join(p.dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name, publisher: 'Sample', displayName: 'Test ' + name, version: '1.2.3', engines: { vscode: '^1.90.0' },
    main: './extension.cjs', activationEvents: ['*'], extensionDependencies: dependencies,
    contributes: {
      commands: [{ command: 'demo.' + name, title: name }],
      languages: [{ id: 'lang-' + name }],
      icons: { ['test-' + name]: { description: name, default: { fontPath: 'test.ttf', fontCharacter: '\\ea60' } } },
    },
  }));
  writeFileSync(join(root, 'extension.cjs'), `
    const vscode = require('vscode');
    exports.activate = () => {
      require('node:fs').writeFileSync(${JSON.stringify(join(root, 'active'))}, 'active');
      vscode.commands.registerCommand('demo.${name}', () => {
        vscode.window.showInformationMessage(JSON.stringify(vscode.extensions.all.map(e => e.id)));
      });
    };
  `);
  return root;
}

test('disabling excludes executable and declarative contributions including transitive dependents', async t => {
  const p = project(t);
  const roots = [
    extension(p, 'consumer', ['Sample.Middle']), extension(p, 'middle', ['SAMPLE.BASE']),
    extension(p, 'base'), extension(p, 'other'),
  ];
  p.env = { CODE_GPUI_DISABLED_EXTENSIONS: '["sample.base"]' };
  const disabled = await launch(t, p, ...roots);
  assert.deepEqual(disabled.ready.extensions.map(e => [e.id, e.root]), [['Sample.other', 3]]);
  assert.deepEqual(disabled.ready.inactive.map(e => [e.name, e.version, e.blockedBy, e.commands.length]),
    ['consumer', 'middle', 'base'].map(name => ['Test ' + name, '1.2.3', 'sample.base', 0]));
  assert.deepEqual(disabled.ready.icons.map(e => [e.id, e.root]), [['test-other', 0]]);
  assert.deepEqual(disabled.ready.languages.filter(id => id.startsWith('lang-')), ['lang-other']);
  disabled.command('demo.other');
  assert.deepEqual(await disabled.message(), ['Sample.other']);
  await disabled.stop();
  for (const root of roots.slice(0, 3)) assert.equal(existsSync(join(root, 'active')), false);
  delete p.env;
  const enabled = await launch(t, p, ...roots);
  assert.equal(enabled.ready.extensions.length, 4);
  assert.equal(enabled.ready.inactive.length, 0);
  enabled.command('demo.consumer');
  assert.equal((await enabled.message()).length, 4);
  await enabled.stop();
  for (const root of roots) assert.equal(existsSync(join(root, 'active')), true);
});

test('a disabled dependency stays unavailable when its package cannot be loaded', async t => {
  const p = project(t);
  p.env = { CODE_GPUI_DISABLED_EXTENSIONS: '["sample.missing"]' };
  const h = await launch(t, p, extension(p, 'consumer', ['sample.missing']));
  assert.equal(h.ready.extensions.length, 0);
  assert.equal(h.ready.inactive[0].blockedBy, 'sample.missing');
  await h.stop();
});
