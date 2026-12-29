import assert from 'node:assert/strict';
import { join } from 'node:path';
import { mkdirSync, readFileSync, writeFileSync, unlinkSync } from 'node:fs';
import test from 'node:test';
import { project, launch } from './helpers.mjs';

test('JSONC settings, configuration events, external updates and workspace file watchers', async t => {
  const p = project(t);
  const settings = join(p.root, '.vscode', 'settings.json');
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(settings, '{\n // keep me\n "demo.value": 1,\n}\n');
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    publisher: 'local', name: 'settings', version: '1.0.0', engines: { vscode: '^1.90.0' }, main: 'test.cjs',
    contributes: { commands: [{ command: 'demo.settings', title: 'Settings' }], configuration: { properties: { 'demo.value': { type: 'number' } } } },
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `
    const { workspace, commands, window } = require('vscode');
    exports.activate = context => {
      commands.registerCommand('demo.write', async value => {
        const config = workspace.getConfiguration('demo');
        const problem = await config.update('value', value, false).then(() => undefined, error => error.message);
        await window.showInformationMessage(JSON.stringify([workspace.getConfiguration('demo').get('value'), problem]));
      });
      commands.registerCommand('demo.value', () =>
        window.showInformationMessage(String(workspace.getConfiguration('demo').get('value'))));
      commands.registerCommand('demo.settings', async () => {
      const message = value => window.showInformationMessage(JSON.stringify(value));
      const config = () => workspace.getConfiguration('demo');
      const watcher = workspace.createFileSystemWatcher('**/*.watch');
      context.subscriptions.push(watcher);
      watcher.onDidCreate(() => message('created'));
      watcher.onDidChange(() => message('changed'));
      watcher.onDidDelete(() => message('deleted'));
      const events = [];
      workspace.onDidChangeConfiguration(e => {
        if (e.affectsConfiguration('demo.value')) {
          const value = config().get('value');
          if (value === 4) message(value);
          else events.push(value);
        }
      });
      const first = config().get('value');
      await config().update('value', 2, true);
      await config().update('value', 3, false);
      const third = config().get('value');
      await config().update('value', undefined, false);
      await message([first, third, config().get('value'), events]);
      });
    };
  `);
  const h = await launch(t, p, p.dir);
  h.command('demo.settings');
  const [first, third, current, events] = await h.message();
  assert.deepEqual([first, third, current], [1, 3, 2]);
  assert.deepEqual(events.slice(-2), [3, 2]);
  assert.match(readFileSync(settings, 'utf8'), /keep me/);
  writeFileSync(settings, '{"demo.value":4}');
  assert.equal(await h.message(), 4);
  // What the window writes counts for the very next command.
  writeFileSync(settings, '{"demo.value":5}');
  h.send({ type: 'settingsWritten' });
  h.command('demo.value');
  assert.equal(await h.message(), 5);
  const path = join(p.root, 'test.watch');
  writeFileSync(path, 'new');
  assert.equal(await h.message(), 'created');
  writeFileSync(path, 'changed');
  assert.equal(await h.message(), 'changed');
  unlinkSync(path);
  assert.equal(await h.message(), 'deleted');

  // New lines look like the others.
  writeFileSync(settings, '{\n\t"other": 1\n}\n');
  h.send({ type: 'command', id: 'demo.write', args: [5] });
  assert.deepEqual(await h.message(), [5, null]);
  assert.equal(readFileSync(settings, 'utf8'), '{\n\t"other": 1,\n\t"demo.value": 5\n}\n');
  // A file with a mistake counts as far as it can be read, and nobody writes to it.
  const wrong = '{"demo.value": 4,, "other": 1}';
  writeFileSync(settings, wrong);
  assert.match((await h.next('error')).text, /Invalid JSONC object/);
  assert.equal(await h.message(), 4);
  h.send({ type: 'command', id: 'demo.write', args: [6] });
  const [value, problem] = await h.message();
  assert.equal(value, 4);
  assert.match(problem, /Please open it to correct errors/);
  assert.equal(readFileSync(settings, 'utf8'), wrong);
  h.send({ type: 'settingsWritten' });
  h.command('demo.value');
  assert.equal(await h.message(), 4);
  await h.stop(/Error: (Invalid JSONC object|Unable to write)/g);
});
