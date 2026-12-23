import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { project, launch } from './helpers.mjs';

function extension(p, name, manifest, source) {
  const root = join(p.dir, name);
  mkdirSync(root);
  writeFileSync(join(root, 'package.json'), JSON.stringify({
    name, publisher: 'sample', version: '1.2.3', engines: { vscode: '^1.95.0' },
    main: './index.cjs', ...manifest,
  }));
  writeFileSync(join(root, 'index.cjs'), source);
  return root;
}

async function start(t) {
  const p = project(t);
  p.preload = './test/proxy-probe.mjs';
  p.env = { CODE_GPUI_TEST_PROXY: 'MainThreadExtensionService' };
  const driver = extension(p, 'driver', { contributes: {
    commands: [{ command: 'driver.run', title: 'Run probe' }],
  } }, `
    const v = require('vscode');
    exports.activate = () => v.commands.registerCommand('driver.run', async op => {
      const proxy = globalThis.testProxy;
      const id = { value: 'sample.driver' };
      const reason = { extensionId: id, activationEvent: 'onCommand:driver.run', startup: false };
      let result;
      if (op === 'activate') {
        for (const value of ['SAMPLE.Second', 'sample.second']) await proxy.$activateExtension({ value }, reason);
        result = v.extensions.getExtension('sample.second').exports.count;
      } else if (op === 'unknown') {
        try { await proxy.$activateExtension({ value: 'sample.missing' }, reason); }
        catch (error) { result = error.message; }
      } else if (op === 'uris') {
        const uris = ['file:///a%20b/東京.js?q#test', 'https://example.org/source?q#foo', 'vscode-remote://host/src'];
        result = await Promise.all(uris.map(async s => v.Uri.revive(await proxy.$asBrowserUri(v.Uri.parse(s))).toString(true)));
      } else if (op === 'marks') {
        await proxy.$setPerformanceMarks([{ name: 'last', startTime: 1204 }, { name: 'first', startTime: 1200 }]);
        result = true;
      } else if (op === 'get') {
        result = (await proxy.$getExtension('sample.SECOND')).identifier.value;
      } else if (op === 'failure') {
        await proxy.$activateExtension({ value: 'sample.failing' }, reason);
      } else if (op === 'error') {
        await proxy.$onExtensionRuntimeError(id, { message: 'runtime probe' });
      }
      if (result !== undefined) await v.window.showInformationMessage(JSON.stringify(result));
    });
  `);
  const second = extension(p, 'second', { activationEvents: ['onLanguage:future'] },
    'let count = 0; exports.activate = () => ({ count: ++count });');
  const failing = extension(p, 'failing', { activationEvents: ['onLanguage:future'] },
    'exports.activate = () => { throw new Error("failed probe"); };');
  const h = await launch(t, p, driver, second, failing);
  const run = op => h.send({ type: 'command', id: 'driver.run', args: [op] });
  return { h, run };
}

test('cross-host activation is case insensitive, idempotent and records the originating extension', async t => {
  const { h, run } = await start(t);
  run('get');
  assert.equal(await h.message(), 'sample.second');
  run('activate');
  assert.equal(await h.message(), 1);
  for (const id of ['sample.driver', 'sample.second']) {
    const will = await h.next('extensionRuntime');
    assert.deepEqual([will.id, will.status], [id, 'Activating']);
    const did = await h.next('extensionRuntime');
    assert.deepEqual([did.id, did.status, did.event, did.errors], [id, 'Active', 'onCommand:driver.run', 0]);
    assert.ok(did.total >= 0);
  }
  run('unknown');
  assert.match(await h.message(), /Unknown extension sample.missing/);
  h.command('workbench.action.showRuntimeExtensions');
  const list = await h.next('pick');
  assert.deepEqual(list.items.map(i => i.description).sort(), ['sample.driver', 'sample.second']);
  h.result(list, list.items.find(i => i.description === 'sample.second').handle);
  const detail = await h.next('pick');
  const info = Object.fromEntries(detail.items.map(i => [i.label, i.description]));
  assert.equal(info['Requested by'], 'sample.driver');
  assert.equal(info['Activation event'], 'onCommand:driver.run');
  assert.match(info['Code loading'], /^\d+ ms$/);
  h.result(detail, undefined, false);
  await h.stop(/Error: Unknown extension sample.missing[^\n]*/);
});

test('browser URIs preserve the original origin for non-file resources and strip local query and fragment', async t => {
  const { h, run } = await start(t);
  run('uris');
  assert.deepEqual(await h.message(), ['vscode-file://vscode-app/a b/東京.js',
    'https://example.org/source?q#foo', 'vscode-remote://host/src']);
  await h.stop();
});

test('startup information carries sorted marks and what each extension took', async t => {
  const { h, run } = await start(t);
  run('marks');
  assert.equal(await h.message(), true);
  h.send({ type: 'startupInfo' });
  const { marks, extensions } = await h.next('startupInfo');
  assert.deepEqual(marks.map(mark => [mark.name, mark.startTime]), [['first', 1200], ['last', 1204]]);
  const [{ load, call, resolve, ...driver }] = extensions;
  assert.deepEqual(driver, { id: 'sample.driver', startup: false, event: 'onCommand:driver.run', requester: 'sample.driver' });
  assert.ok([load, call, resolve].every(Number.isFinite));
  await h.stop();
});

test('runtime errors keep the extension active while activation errors mark it failed', async t => {
  const { h, run } = await start(t);
  run('error');
  assert.match((await h.next('error')).text, /sample.driver: runtime probe/);
  await h.next('extensionRuntime');
  await h.next('extensionRuntime');
  const error = await h.next('extensionRuntime');
  assert.deepEqual([error.status, error.errors], ['Active', 1]);
  run('failure');
  assert.match((await h.next('error')).text, /failed probe/);
  await h.next('extensionRuntime');
  assert.equal((await h.next('extensionRuntime')).status, 'Activation failed');
  await h.stop(/Error: .*?(failed probe|runtime probe).*$/gm);
});
