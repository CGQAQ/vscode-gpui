import assert from 'node:assert/strict';
import fs from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { project } from './helpers.mjs';
import { createStorage } from '../src/extension-storage.mjs';
import { commitProfileFiles, profileFile, profileLimit } from '../src/profile-files.mjs';

test('a failed final rename restores previous contents, removes new entries and cleans staged files', t => {
  const { dir } = project(t);
  const paths = ['settings.json', 'new.json', 'global.json'].map(name => join(dir, name));
  fs.writeFileSync(paths[0], '\uFEFF{/* keep */}\r\n');
  fs.writeFileSync(paths[2], '{"untouched":"yes"}');
  const original = paths.map(profileFile);
  const files = fs.readdirSync(dir);
  const rename = fs.renameSync;
  t.mock.method(fs, 'renameSync', (temp, dest) => {
    if (dest === paths[2]) throw new Error('write failure');
    return rename(temp, dest);
  });
  assert.throws(() => commitProfileFiles(original.map(file => ({ file, text: '{}' }))), /write failure/);
  assert.deepEqual(paths.map(profileFile), original);
  assert.deepEqual(fs.readdirSync(dir), files);
});

test('staging and late compare failures preserve independent updates', t => {
  const { dir } = project(t);
  const paths = ['settings.json', 'other.json'].map(name => join(dir, name));
  fs.writeFileSync(paths[0], '{}');
  const [first, second] = paths.map(profileFile);
  const files = fs.readdirSync(dir);
  const changes = [{ file: first, text: '{"editor.tabSize":4}' }, { file: second, text: ' '.repeat(profileLimit + 1) }];
  assert.throws(() => commitProfileFiles(changes), /too large/);
  assert.deepEqual(fs.readdirSync(dir), files);
  fs.writeFileSync(second.path, 'new in another window');
  changes[1].text = '{}';
  assert.throws(() => commitProfileFiles(changes), /changed/);
  assert.deepEqual(profileFile(first.path), first);
  assert.equal(profileFile(second.path).text, 'new in another window');
  assert.throws(() => profileFile(dir), /Unsupported/);
});

test('sync registration persists per version and never crosses into workspace or workbench storage', t => {
  const { dir } = project(t);
  const id = 'test.profiles';
  const create = version => createStorage((shared, key) => join(dir,
    (shared ? 'global-' : 'workspace-') + Buffer.from(key).toString('hex')),
  [{ identifier: { value: id }, version }]);
  const v1 = create('1.0.0');
  const register = (id, version, keys) => v1.service.$registerExtensionStorageKeysToSync({ id, version }, keys);
  register('other.extension', '1.0.0', ['theme']);
  register(id, '2.0.0', ['theme']);
  register('workbench/ui', '1.0.0', ['theme']);
  assert.deepEqual(fs.readdirSync(dir), ['project']);
  register(id, '1.0.0', ['theme', 'theme']);
  v1.service.$setValue(false, id, { theme: 'dark' });
  const list = version => [...create(version).profile.selections()];
  const [current] = list('1.0.0');
  assert.deepEqual([...current.keys], ['theme']);
  assert.equal(profileFile(current.path).text, undefined);
  assert.deepEqual(list('2.0.0'), []);
  register(id, '1.0.0', ['count']);
  assert.deepEqual([...list('1.0.0')[0].keys], ['count']);
  register(id, '1.0.0', [null]);
  assert.deepEqual(list('1.0.0'), []);
});
