import assert from 'node:assert/strict';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { basename, join, posix, win32 } from 'node:path';
import { executables, localPath, resolveLocal, sameCommand } from '../src/mcp/paths.mjs';
import { trackStops } from '../src/mcp/shutdown.mjs';
import { test } from 'node:test';
import { launch, project } from './helpers.mjs';

async function fixture(t, settings, user) {
  const p = project(t);
  p.env = { MCP_HOST_ONLY: 'never-forward-this', MCP_MOCK_LOG: join(p.dir, 'network.log') };
  p.preload = './test/mcp-fixture/mock-fetch.mjs';
  if (user) {
    mkdirSync(join(p.dir, 'state'));
    writeFileSync(join(p.dir, 'state/settings.json'), JSON.stringify(user));
    p.env.MCP_TEST_COMMAND = process.execPath;
  }
  if (settings) {
    mkdirSync(join(p.root, '.vscode'));
    writeFileSync(join(p.root, '.vscode/settings.json'), JSON.stringify(settings));
  }
  const h = await launch(t, p, 'test/mcp-fixture');
  const op = (...args) => h.send({ type: 'command', id: 'test.mcp', args });
  const list = async () => {
    h.command('workbench.mcp.listServer');
    const picker = await h.next('pick');
    assert.equal(picker.title, 'MCP Servers');
    assert.equal(picker.items.length, 1);
    assert.equal(picker.items[0].description, 'local.mcp');
    h.result(picker, 0);
    return picker;
  };
  const confirm = async (button = 'Start Once', approve = true) => {
    const prompt = await h.next('modalMessage');
    assert.ok(prompt.buttons[0].isCloseAffordance);
    assert.equal(prompt.buttons[1].label, button);
    assert.doesNotMatch(prompt.detail, /example-hidden|never-forward-this|local-example-only/);
    if (approve) h.result(prompt, 1);
    return prompt;
  };
  const record = () => {
    const log = join(p.root, 'mcp-fixture.log');
    return existsSync(log) ? readFileSync(log, 'utf8') : '';
  };
  const stop = async () => assert.doesNotMatch(await h.stop(), /private-diagnostic|example-hidden|never-forward-this|local-example-only/);
  return { p, h, op, list, confirm, stop, record };
}

test('MCP discovery is lazy and read-only. Only a reviewed launch starts the synthetic process.', async t => {
  const { h, op, list, confirm, stop, record } = await fixture(t);
  assert.ok(h.ready.builtinCommands.some(c => c.id === 'workbench.mcp.listServer'));
  const picker = await list();
  assert.equal(picker.items[0].label, 'Fixture MCP');
  const denied = await confirm(undefined, false);
  assert.match(denied.detail, /Extension local\.mcp.*Executable .*node.*Arguments .*server\.cjs.*Directory .*Environment .*GPUI_SAMPLE/s);
  h.result(denied, 0);
  op('observe');
  assert.deepEqual(await h.message(), [{ label: 'Fixture MCP', command: basename(process.execPath), args: [], env: {} }]);
  op('request');
  assert.equal(await h.message(), 'done');
  assert.ok(!h.pendingTypes().includes('pick'));
  assert.equal(record(), '');
  await list();
  await confirm();
  const results = await h.next('pick');
  assert.deepEqual(results.items.map(i => i.label), ['Local normal', 'fixture.first', 'fixture.second', 'Sample resource', 'Sample prompt']);
  assert.match(results.items[0].detail, /server diagnostics/);
  assert.match(record(), /^started\ninitialize\nnotifications\/initialized\n(?:tools\/list\n-32601|-32601\ntools\/list)\ntools\/list\nresources\/list\nprompts\/list\nclosed\n$/);
  h.result(results, 1);
  const detail = await h.next('modalMessage');
  assert.match(detail.detail, /Read-only inspection sample/);
  h.result(detail, 0);
  op('dispose');
  assert.deepEqual(await h.message(), []);
  await stop();
});

async function mode(t, name) {
  const f = await fixture(t);
  const { h, op, list } = f;
  await list();
  const prompt = await h.next('modalMessage');
  h.result(prompt, 0);
  op('observe');
  await h.message();
  op('change', name);
  assert.deepEqual(await h.message(), []);
  f.snapshot = await h.message();
  return f;
}

test('MCP HTTP requires destination-specific account approval and closes the session after listing', async t => {
  const { p, h, list, snapshot, confirm, stop } = await mode(t, 'https-auth');
  const log = p.env.MCP_MOCK_LOG;
  assert.deepEqual(snapshot, [{ label: 'Synthetic HTTPS', url: 'https://fixture.invalid/', headers: {} }]);
  for (const approved of [false, true]) {
    await list();
    const approval = await confirm();
    assert.match(approval.detail, /https:\/\/fixture.invalid\/https-auth.*x-sample.*fixture-auth/s);
    const picker = await h.next('pick');
    assert.equal(picker.items[0].label, 'Fake account');
    h.result(picker, 0);
    const auth = await confirm('Allow Once', false);
    assert.match(auth.detail, /Account Fake account.*https:\/\/fixture.invalid\/https-auth.*Scopes read/s);
    assert.ok(!existsSync(log));
    h.result(auth, Number(approved));
    if (!approved) assert.match((await h.next('message')).text, /No approved authentication/);
  }
  const results = await h.next('pick');
  assert.equal(results.items[1].label, 'authenticated.sample');
  const requests = readFileSync(log, 'utf8');
  assert.match(requests, /initialize true/);
  assert.match(requests, /DELETE true/);
  assert.doesNotMatch(requests, /false|unapproved/);
  h.result(results, undefined, false);
  await stop();
});

test('MCP re-fetches the selected session after consent even without a provider event', async t => {
  const { p, h, op, list, confirm, stop } = await mode(t, 'https-auth');
  for (const change of ['removed', 'replaced', 'account', 'scopes']) {
    op('session', 'normal');
    assert.equal(await h.message(), 'done');
    await list();
    await confirm();
    h.result(await h.next('pick'), 0);
    const prompt = await confirm('Allow Once', false);
    op('session', change);
    assert.equal(await h.message(), 'done');
    h.result(prompt, 1);
    assert.match((await h.next('message')).text, /No approved authentication/);
    assert.ok(!existsSync(p.env.MCP_MOCK_LOG));
  }
  await stop();
});

test('MCP HTTP refuses redirected destinations and OAuth metadata challenges before any follow-up request', async t => {
  const { h, op, p, list, confirm, stop } = await mode(t, 'https-redirect');
  await list();
  await confirm();
  assert.match((await h.next('message')).text, /Could not inspect/);
  op('change', 'https-challenge');
  assert.deepEqual(await h.message(), []);
  await h.message();
  await list();
  await confirm();
  assert.match((await h.next('message')).text, /Could not inspect/);
  assert.equal(readFileSync(p.env.MCP_MOCK_LOG, 'utf8'),
    'fixture.invalid /https-redirect initialize false\nfixture.invalid /https-challenge initialize false\n');
  await stop();
});

test('MCP resolution is independently confirmed, cancellable and followed by final argv review', async t => {
  const { h, op, list, confirm, record, stop } = await mode(t, 'normal');
  async function resolver(mode) {
    op('resolve', mode);
    assert.deepEqual(await h.message(), []);
    assert.equal((await h.message())[0].label, 'Fixture MCP');
    await list();
    await confirm('Resolve');
  }
  await resolver('resolving');
  assert.equal(await h.message(), 'resolving');
  h.command('workbench.mcp.stopServer');
  assert.equal(await h.message(), 'cancelled');
  assert.equal(record(), '');
  await resolver('initial');
  const approval = await confirm();
  assert.match(approval.detail, /"resolved"/);
  const result = await h.next('pick');
  assert.equal(result.items[0].label, 'Local resolved');
  h.result(result, undefined, false);
  await stop();
});

test('MCP replacement cancels old provision, invalidates open approvals and publishes only latest definitions', async t => {
  const { h, op, list, confirm, record, stop } = await mode(t, 'normal');
  await list();
  const stale = await confirm(undefined, false);
  op('change', 'delay');
  const first = [await h.message(), await h.message()];
  assert.ok(first.includes('pending') && first.some(value => Array.isArray(value) && !value.length));
  h.result(stale, 1);
  op('change', 'folder');
  assert.equal(await h.message(), 'discarded');
  assert.equal((await h.message())[0].label, 'Fixture MCP');
  op('release');
  assert.equal(await h.message(), 'done');
  await list();
  assert.equal(record(), '');
  const approval = await confirm();
  assert.doesNotMatch(approval.detail, /workspaceFolder/);
  const results = await h.next('pick');
  assert.equal(results.items[0].label, 'Local folder');
  h.result(results, undefined, false);
  await stop();
});

test('MCP policy deny beats local allow. Account and process environments stay private.', async t => {
  const deny = { 'chat.mcp.deniedServers': [{ serverCommand: [
    '$' + '{MCP_TEST_COMMAND}', join(process.cwd(), 'test/mcp-fixture/server.cjs'), 'normal',
  ] }] };
  const { h, list, record, stop } = await fixture(t,
    { 'chat.mcp.allowedServers': [{ serverName: 'Fixture MCP' }] }, deny);
  await list();
  assert.match((await h.next('message')).text, /Cannot approve/);
  assert.ok(!h.pendingTypes().includes('modalMessage'));
  assert.equal(record(), '');
  await stop();
});

test('MCP rejects unsafe launch overrides, directory escapes and workspace substitution after review', async t => {
  const { p, h, op, list, confirm, record, stop } = await mode(t, 'inject');
  await list();
  assert.match((await h.next('message')).text, /Cannot approve/);
  op('change', 'outside');
  assert.deepEqual(await h.message(), []);
  await h.message();
  await list();
  assert.match((await h.next('message')).text, /Cannot approve/);
  op('change', 'normal');
  assert.deepEqual(await h.message(), []);
  await h.message();
  await list();
  const waiting = await confirm(undefined, false);
  renameSync(p.root, join(p.dir, 'replaced'));
  mkdirSync(p.root);
  h.result(waiting, 1);
  assert.match((await h.next('message')).text, /Cannot approve/);
  assert.equal(record(), '');
  await stop();
});

test('MCP invalid responses end inspection and close the local transport', async t => {
  const { h, list, confirm, record, stop } = await mode(t, 'invalid');
  await list();
  await confirm();
  assert.match((await h.next('message')).text, /Could not inspect/);
  assert.match(record(), /initialize\nclosed/);
  await stop();
});

test('MCP cancellation, provider disposal and trust changes reap an unresponsive local server', async t => {
  // Windows refuses to move the working directory of a running server.
  const reasons = ['progress', 'dispose', ...(process.platform === 'win32' ? [] : ['trust'])];
  for (const reason of reasons) await t.test(reason, async t => {
    const { p, h, op, list, confirm, record, stop } = await mode(t, 'stall');
    await list();
    await confirm();
    let state;
    do { state = await h.next('progress'); } while (!state.title?.startsWith('Inspecting') || state.done);
    async function untilClosed(path, content) {
      const end = Date.now() + 5000;
      while (Date.now() < end) {
        if (existsSync(path) && readFileSync(path, 'utf8').includes(content)) return;
        await new Promise(resolve => setTimeout(resolve, 25));
      }
      assert.fail('Missing MCP process marker ' + content);
    }
    let directory = p.root;
    await untilClosed(join(directory, 'mcp-fixture.log'), 'initialize');
    assert.ok(state.cancellable);
    if (reason === 'progress') h.send({ type: 'cancelProgress', id: state.id });
    if (reason === 'dispose') op('dispose');
    if (reason === 'trust') {
      directory = join(p.dir, 'moved');
      renameSync(p.root, directory);
      mkdirSync(p.root);
      assert.equal(record(), '');
    }
    await untilClosed(join(directory, 'mcp-fixture.log'), 'closed');
    assert.equal((await h.next('progress')).done, true);
    assert.ok(!h.pendingTypes().includes('pick'));
    await stop();
  });
});

test('MCP command denials match every Windows spelling and stay exact elsewhere', () => {
  const denied = ['C:\\Tools\\node.exe', 'D:/servers/Run.js', '--port=1'];
  const launched = ['c:\\tools\\NODE.exe', 'd:\\servers\\run.js', '--port=1'];
  assert.ok(sameCommand(denied, launched, win32));
  assert.ok(!sameCommand(denied, launched.slice(0, 2), win32));
  assert.ok(!sameCommand(denied, launched.with(2, '--port=2'), win32));
  assert.ok(sameCommand(['/bin/node', 'a.js'], ['/bin/node', 'a.js'], posix));
  assert.ok(!sameCommand(['/bin/node', 'a.js'], ['/bin/Node', 'a.js'], posix));
});

test('Windows MCP paths exclude UNC and device names from executables, PATH and filesystem probes', () => {
  const root = 'C:\\workspace';
  for (const file of ['\\\\host\\share\\x.js', '//host/share/x.js', '\\\\?\\UNC\\host\\share\\x.js',
    '\\\\.\\pipe\\service', '\\\\?\\C:\\x.js', '\\??\\C:\\x.js', 'C:driveRelative.js',
    '\\implicit.js', '/implicit.js', 'C:\\NUL.exe', 'C:\\aux\\x.js', 'C:\\x:alternate.js']) {
    assert.ok(!localPath(file, win32), file);
    assert.deepEqual(executables(file, 'C:\\bin', win32), [], file);
    assert.throws(() => resolveLocal(root, file, win32), /Invalid MCP path/, file);
  }
  assert.deepEqual(executables('node', '\\\\host\\share;C:\\bin;\\\\?\\C:\\bin;.;\\windows', win32), ['C:\\bin\\node.exe']);
  assert.equal(resolveLocal(root, 'test\\server.cjs', win32), root + '\\test\\server.cjs');
});

test('MCP retains an unacknowledged shutdown after two attempts, until the actual stop arrives', async () => {
  const calls = [];
  const tracker = trackStops(id => { calls.push(id); }, 5);
  tracker.track(17);
  assert.equal(await tracker.close(17), false);
  assert.deepEqual(calls, [17, 17]);
  assert.deepEqual(tracker.unconfirmed, [17]);
  tracker.confirm(99);
  assert.deepEqual(tracker.unconfirmed, [17]);
  tracker.confirm(17);
  assert.deepEqual(tracker.unconfirmed, []);
  assert.equal(await tracker.close(17), true);
  assert.equal(calls.length, 2);
});

test('a stalled initial MCP provider times out independently so a healthy server remains usable', async t => {
  const { h, op, list, confirm, stop } = await fixture(t);
  op('stall');
  assert.equal(await h.message(), 'done');
  await list();
  assert.equal(await h.message(), 'provision cancelled');
  await confirm();
  const results = await h.next('pick');
  assert.equal(results.items[1].label, 'fixture.first');
  h.result(results, undefined, false);
  await stop();
});

test('host disconnect force-stops the owned MCP process even if it ignores stdin EOF', async t => {
  const { list, confirm, record, stop } = await mode(t, 'stubborn');
  await list();
  await confirm();
  for (let i = 0; i < 100 && !record().includes('pid='); ++i) await new Promise(resolve => setTimeout(resolve, 25));
  const pid = Number(record().match(/pid=(\d+)/)?.[1]);
  assert.ok(pid > 0);
  process.kill(pid, 0);
  await stop();
  assert.throws(() => process.kill(pid, 0), { code: 'ESRCH' });
});
