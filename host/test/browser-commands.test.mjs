import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { launch, project, tabless } from './helpers.mjs';

const start = async (t, code) => {
  const p = project(t);
  writeFileSync(join(p.dir, 'package.json'), JSON.stringify({
    name: 'browser', publisher: 'local', version: '1.0.0', engines: { vscode: '^1.110.0' },
    main: 'test.cjs', activationEvents: ['*'],
  }));
  writeFileSync(join(p.dir, 'test.cjs'), `const v = require('vscode'); exports.activate = ${code}`);
  return launch(t, p, p.dir);
};

test('extensions read the settings of browser tabs and run their commands', { skip: tabless }, async t => {
  const h = await start(t, async () => {
    const names = [
      'openLocalhostLinks', 'showInTitleBar', 'searchEngine', 'maxHistoryEntries', 'newTabPlacement',
      'pageZoom', 'dataStorage', 'autoReloadOnFileChange', 'userAgent',
    ];
    const settings = v.workspace.getConfiguration('workbench.browser');
    const all = await v.commands.getCommands(true);
    const commands = [
      'newTab', 'hardReload', 'showHistory', 'open', 'zoomIn', 'showFind', 'clearGlobalStorage', 'managePermissions',
      'toggleDeviceEmulation', 'pickDevicePreset',
    ].map(name => 'workbench.action.browser.' + name);
    await v.window.showInformationMessage(JSON.stringify({
      defaults: names.map(name => settings.inspect(name).defaultValue),
      missing: commands.filter(id => !all.includes(id)),
    }));
    for (const id of commands) await v.commands.executeCommand(id);
  });
  assert.deepEqual(await h.message(), {
    defaults: [false, 'whenOpen', 'bing', 200, 'activeGroup', 'Match Window', 'default', true, ''], missing: [],
  });
  for (const name of [
    'newTab', 'hardReload', 'showHistory', 'open', 'zoomIn', 'showFind', 'clearGlobalStorage', 'managePermissions',
    'toggleDeviceEmulation', 'pickDevicePreset',
  ]) {
    const request = await h.next('nativeCommand');
    assert.equal(request.id, 'workbench.action.browser.' + name);
    h.result(request);
  }
  await h.stop();
});

test('the command to open a page can use a tab again', async t => {
  const h = await start(t, () => {
    v.commands.registerCommand('test.open', async target => {
      const ok = await v.commands.executeCommand('workbench.action.browser.open', target)
        .then(value => value, () => 'failed');
      await v.window.showInformationMessage(JSON.stringify(ok));
    });
    return v.window.showInformationMessage('"ready"');
  });
  assert.equal(await h.message(), 'ready');
  const shown = { id: 'a', url: 'http://localhost:3000/app/one?theme=dark', title: 'One' };
  h.send({ type: 'browserTabs', tabs: [shown], active: 'a' });
  const open = async target => {
    h.send({ type: 'command', id: 'test.open', args: [target] });
    const event = await h.next('browserTab');
    h.result(event, true);
    assert.equal(await h.message(), true);
    const { type, requestId, ...rest } = event;
    return rest;
  };
  const url = 'http://localhost:3000/app/two';
  const plain = { op: 'open', url, preserveFocus: false, inactive: false };
  assert.deepEqual(await open(url), plain);
  assert.deepEqual(await open({ url, openToSide: true }), { ...plain, side: true });
  for (const reuseUrlFilter of ['http://localhost:3000/**', 'http://localhost:*/app/*?theme=d*']) {
    assert.deepEqual(await open({ url, reuseUrlFilter }), { ...plain, reuse: 'a' }, reuseUrlFilter);
  }
  for (const reuseUrlFilter of ['https://localhost:3000/**', 'http://localhost:4000/**', 'http://localhost:3000/app/*?theme=light']) {
    assert.deepEqual(await open({ url, reuseUrlFilter }), plain, reuseUrlFilter);
  }
  // Without an address the tab only comes to the front.
  assert.deepEqual(await open({ reuseUrlFilter: 'http://localhost:3000/**' }), { op: 'focus', id: 'a' });
  h.send({ type: 'command', id: 'test.open', args: ['file:///etc/passwd'] });
  assert.equal(await h.message(), 'failed');
  await h.stop();
});
