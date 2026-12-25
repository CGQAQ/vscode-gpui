// What the extensions of another computer add to the window.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import fixture from './remote-fixture/server.cjs';
import { link } from './remote-link.mjs';

const server = await buildServer();
const { filesOf, fits } = await import(pathToFileURL(join(server, 'out/client.js')).href);

test('only a server of the same version runs extensions', () => {
  for (const known of [{ commit: 'c1c08d4e0' }, { version: '1.150.0', commit: 'other' }, { version: '1.150.04523' }]) assert.ok(fits(known), JSON.stringify(known));
  for (const other of [{ version: '1.150.1', commit: 'other' }, { version: '1.149.0' }, { version: '11.150.0' }, { version: '1.150.0-insider' }, {}])
    assert.ok(!fits(other), JSON.stringify(other));
});

test('files of a manifest are inside of the extension', () => {
  const contributes = { commands: [{ command: 'a', icon: { light: './a/light.svg', dark: 'a\\dark.svg' } }, { icon: '$(gear)' }],
    jsonValidation: [{ fileMatch: 'x', url: './schema.json' }, { url: 'https://example.com/schema.json' }],
    grammars: [{ path: '../../secret' }, { path: '/etc/passwd' }, { path: 'C:/x' }, { path: './g.json' }], views: { explorer: [{ id: 'v', icon: 7 }] } };
  assert.deepEqual(filesOf({ icon: 'icon.png', contributes }).toSorted(), ['a/dark.svg', 'a/light.svg', 'g.json', 'icon.png', 'schema.json']);
  assert.deepEqual(filesOf({}), []);
});

test('a copy has the manifest and what it names, but no program', async t => {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const put = (root, name, value) => {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    writeFileSync(join(root, name), typeof value === 'string' ? value : JSON.stringify(value));
  };
  const own = join(dir, 'server/extensions/test.box-1.0.0');
  const manifest = { publisher: 'test', name: 'box', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './main.js', displayName: '%name%', activationEvents: [],
    contributes: { commands: [{ command: 'box.run', title: '%run%', icon: './run.svg' }], themes: [{ label: 'Box', uiTheme: 'vs-dark', path: './themes/box.json' }],
      menus: { 'explorer/context': [{ command: 'box.run', when: 'resourceScheme == file' }] },
      iconThemes: [{ id: 'box', label: 'Box', path: './icons.json' }], snippets: [{ language: 'x', path: './gone.json' }] } };
  put(own, 'package.json', manifest);
  put(own, 'package.nls.json', { name: 'The Box', run: 'Run' });
  put(own, 'main.js', 'exports.activate = () => {};');
  put(own, 'readme.md', '# Box');
  put(own, 'run.svg', '<svg/>');
  put(own, 'icons.json', {});
  put(own, 'themes/box.json', { include: './base.json' });
  put(own, 'themes/base.json', { colors: {} });
  const running = await fixture.startServer({ server, dir });
  const { host, port, token } = running;
  const c = await link(() => ({ host, port, token }));
  t.after(async () => {
    await c.end();
    await running.stop();
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const ask = () => c.ask('there', '/', { cache: join(dir, 'cache'), language: 'en' });
  const { list, ...first } = await ask();
  // src/workbench/distant/extensions.rs looks there, too.
  assert.equal(basename(dirname(list)), '9714377b31724ef6');
  assert.deepEqual(first, { version: '1.150.0', fits: true, changed: true });
  const { extensions, commit, version } = JSON.parse(readFileSync(list, 'utf8'));
  assert.deepEqual([version, commit], ['1.150.0', 'c1c08d4']);
  assert.equal(extensions.length, 1);
  const [{ root, id, location, builtin }] = extensions;
  assert.deepEqual([id, extensions[0].version], ['test.box', '1.0.0']);
  assert.equal(builtin, false);
  assert.equal(location.toLowerCase(), `vscode-remote://test%2Bplain${pathToFileURL(own).pathname}`.replace(/(\/)([a-z]):/i, '$1$2%3A').toLowerCase());
  const copied = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
  assert.equal(copied.displayName, 'The Box');
  assert.equal(copied.contributes.commands[0].title.value ?? copied.contributes.commands[0].title, 'Run');
  // Files over there have another scheme here.
  assert.equal(copied.contributes.menus['explorer/context'][0].when, "resourceScheme == 'vscode-remote'");
  assert.equal(copied.contributes.iconThemes, undefined);
  const has = name => existsSync(join(root, name));
  assert.deepEqual(['run.svg', 'themes/box.json', 'themes/base.json', 'readme.md', 'main.js', 'icons.json', 'gone.json'].map(has), [true, true, true, true, false, false, false]);
  assert.match(c.logs.join('\n'), /test\.box: gone\.json is missing here/);

  assert.deepEqual(await ask(), { list, version: '1.150.0', fits: true, changed: false });
});
