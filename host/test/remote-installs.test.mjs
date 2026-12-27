// Extensions are installed on another computer, by the real server of VS Code.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import test from 'node:test';
import { crc32 } from 'node:zlib';
import { buildServer } from '../build-server.mjs';
import fixture from './remote-fixture/server.cjs';
import { link } from './remote-link.mjs';

const server = await buildServer();

/** A ZIP file without compression. */
function pack(files) {
  const parts = [], list = [];
  let at = 0;
  for (const [name, value] of Object.entries(files)) {
    const title = Buffer.from(name), bytes = Buffer.from(value), about = Buffer.alloc(26);
    about.writeUInt16LE(20, 0);
    about.writeUInt32LE(crc32(bytes), 10);
    about.writeUInt32LE(bytes.length, 14);
    about.writeUInt32LE(bytes.length, 18);
    about.writeUInt16LE(title.length, 22);
    const end = Buffer.alloc(14);
    end.writeUInt32LE(at, 10);
    parts.push(Buffer.from('PK\x03\x04', 'latin1'), about, title, bytes);
    list.push(Buffer.from('PK\x01\x02\x14\x00', 'latin1'), about, end, title);
    at += 30 + title.length + bytes.length;
  }
  const size = list.reduce((sum, part) => sum + part.length, 0), end = Buffer.alloc(22), count = Object.keys(files).length;
  end.write('PK\x05\x06', 0, 'latin1');
  end.writeUInt16LE(count, 8);
  end.writeUInt16LE(count, 10);
  end.writeUInt32LE(size, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, ...list, end]);
}

test('an extension is installed on the other computer and removed there', async t => {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-')));
  const running = await fixture.startServer({ server, dir });
  const { host, port, token } = running, place = () => ({ host, port, token });
  // The server asks the first window for files, so this one must not matter.
  const first = await link(place);
  await first.until('connected');
  const c = await link(place);
  t.after(async () => {
    await c.end();
    await first.end();
    await running.stop();
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const known = async () => {
    const { list } = await c.ask('there', '/', { cache: join(dir, 'cache'), language: 'en' });
    return JSON.parse(readFileSync(list, 'utf8')).extensions.map(({ root }) => JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'))).map(({ name, version }) => name + ' ' + version);
  };
  const vsix = (name, version, more = {}) => {
    const path = join(dir, `${name}-${version}.vsix`);
    writeFileSync(path, pack({
      'extension/package.json': JSON.stringify({ publisher: 'Test', name, version, engines: { vscode: '^1.90.0' }, main: './main.js', activationEvents: [], ...more }),
      'extension/main.js': '// ' + version, 'extension/large.bin': Buffer.alloc(2.5 * 1024 * 1024, version),
    }));
    return path;
  };
  assert.deepEqual(await known(), []);
  assert.deepEqual(await c.ask('install', '/', { vsix: vsix('box', '1.0.0') }), { id: 'test.box', version: '1.0.0' });
  assert.deepEqual(await known(), ['box 1.0.0']);
  const root = join(dir, 'server/extensions/test.box-1.0.0');
  assert.equal(readFileSync(join(root, 'main.js'), 'utf8'), '// 1.0.0');
  assert.deepEqual(readFileSync(join(root, 'large.bin')), Buffer.alloc(2.5 * 1024 * 1024, '1.0.0'));

  // A newer version takes its place, and one can need another.
  await c.ask('install', '/', { vsix: vsix('box', '1.1.0'), exact: true });
  await c.ask('install', '/', { vsix: vsix('lid', '1.0.0', { extensionDependencies: ['test.box'] }) });
  assert.deepEqual((await known()).toSorted(), ['box 1.1.0', 'lid 1.0.0']);
  const list = JSON.parse(readFileSync(join(dir, 'server/extensions/extensions.json'), 'utf8'));
  assert.equal(list.find(({ identifier }) => identifier.id === 'test.box').metadata.pinned, true);

  // The server says no itself, and no file stays behind.
  await assert.rejects(c.ask('install', '/', { vsix: vsix('old', '1.0.0', { engines: { vscode: '^9.0.0' } }) }), /not compatible/);
  await assert.rejects(c.ask('uninstall', '/', { extension: 'test.box' }), /'?lid/i);
  await assert.rejects(c.ask('uninstall', '/', { extension: 'test.gone' }), /test\.gone is not installed there/);
  const packages = join(dir, 'server/data/CachedExtensionVSIXs');
  assert.deepEqual(existsSync(packages) ? readdirSync(packages) : 'missing', []);

  await c.ask('uninstall', '/', { extension: 'Test.Lid' });
  await c.ask('uninstall', '/', { extension: 'test.box' });
  assert.deepEqual(await known(), []);

  // An extension that somebody writes there runs from its folder, and stays in it.
  const own = join(dir, 'own tool'), there = decodeURIComponent(pathToFileURL(own).pathname);
  await assert.rejects(c.ask('load', there, {}), /This folder has no extension/);
  mkdirSync(own);
  writeFileSync(join(own, 'package.json'), JSON.stringify({ publisher: 'Test', name: 'own', version: '0.1.0', engines: { vscode: '^1.90.0' }, main: './main.js' }));
  writeFileSync(join(own, 'main.js'), '');
  assert.deepEqual(await c.ask('load', there, {}), { id: 'test.own', version: '0.1.0' });
  assert.deepEqual(await known(), ['own 0.1.0']);
  await c.ask('load', there, {});
  assert.deepEqual(await known(), ['own 0.1.0']);
  await c.ask('uninstall', '/', { extension: 'test.own' });
  assert.deepEqual(await known(), []);
  assert.ok(existsSync(join(own, 'main.js')));

  const { target, sides } = await c.ask('sides', '/', { manifests: [{ publisher: 'a', name: 'b', main: 'x' }, { publisher: 'a', name: 'theme' }], kinds: { 'A.b': 'ui' } });
  assert.match(target, /^(win32|darwin|linux|alpine)-\w+$/);
  assert.deepEqual(sides, ['here', 'here']);
  // Most people have no such setting.
  assert.deepEqual((await c.ask('sides', '/', { manifests: [{ publisher: 'a', name: 'b', main: 'x' }], kinds: null })).sides, ['there']);
});
