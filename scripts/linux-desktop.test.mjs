import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { files, install, remove, word } from './linux-desktop.mjs';

const repo = join(import.meta.dirname, '..');
const read = file => readFileSync(join(repo, file), 'utf8');

/** The groups of a desktop file with their values. */
function groups(text) {
  const found = {};
  let group;
  for (const line of text.trimEnd().split('\n').filter(Boolean)) {
    const [, name] = line.match(/^\[(.+)\]$/) ?? [];
    if (name) group = found[name] = {};
    else {
      const [, key, value] = line.match(/^([A-Za-z-]+)=(.*)$/) ?? assert.fail(line);
      assert(!(key in group), line);
      group[key] = value;
    }
  }
  return found;
}

/** The words of Exec, as a desktop reads them. */
function words(value) {
  const text = value.replaceAll('\\\\', '\\');
  const all = [];
  for (const [, quoted, plain] of text.matchAll(/"((?:[^"\\]|\\.)*)"|(\S+)/g)) {
    all.push(quoted?.replace(/\\(.)/g, '$1') ?? plain);
  }
  return all;
}

test('the entries belong to the windows, the address and the workspaces', () => {
  const app = groups(read('assets/linux/code-gpui.desktop'));
  const entry = app['Desktop Entry'];
  const [, id] = read('src/workbench/frame/mark.rs').match(/const ID: &str = "(.+)"/);
  assert(files[`applications/${id}.desktop`]);
  assert.equal(entry.StartupWMClass, id);
  for (const action of entry.Actions.split(';').filter(Boolean)) assert(app['Desktop Action ' + action].Exec);

  const link = groups(read('assets/linux/code-gpui-url-handler.desktop'))['Desktop Entry'];
  const [, scheme] = read('scripts/Info.plist').match(/CFBundleURLSchemes<\/key>\s*<array>\s*<string>(.+)<\/string>/);
  assert.equal(link.MimeType, `x-scheme-handler/${scheme};`);
  assert.deepEqual(words(link.Exec), ['code-gpui', '--open-url', '--', '%U']);

  const [, type] = read('assets/linux/code-gpui-workspace.xml').match(/type="(.+)"/);
  assert.equal(entry.MimeType, type + ';');
  for (const { Icon } of [entry, link]) assert(files[`icons/hicolor/scalable/apps/${Icon}.svg`]);
  assert.equal(readFileSync(join(repo, 'assets/icon/code-gpui.png')).readUInt32BE(16), 128);
});

test('a path with odd characters stays one word', () => {
  for (const path of ['/a/code-gpui', '/my "own" $HOME/`x`/b\\c']) {
    assert.deepEqual(words(word(path) + ' %F'), [path, '%F']);
  }
  assert.equal(word('/a b$'), '"/a b\\\\$"');
  for (const path of ['/a\nExec=b', '/50%/a']) assert.throws(() => word(path));
});

test('everything goes in and out again', t => {
  const share = mkdtempSync(join(tmpdir(), 'gpui-share-'));
  t.after(() => rmSync(share, { recursive: true }));
  install(share, '/opt/my apps/code-gpui');
  const app = groups(readFileSync(join(share, 'applications/code-gpui.desktop'), 'utf8'));
  assert.deepEqual(words(app['Desktop Entry'].Exec), ['/opt/my apps/code-gpui', '%F']);
  assert.deepEqual(words(app['Desktop Action new-empty-window'].Exec), ['/opt/my apps/code-gpui', '--new-window']);
  remove(share);
  for (const file of Object.keys(files)) assert(!existsSync(join(share, file)), file);
});
