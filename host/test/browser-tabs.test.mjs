import assert from 'node:assert/strict';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

const first = { id: 'a', url: 'https://example.invalid/start', title: 'Start' };
const second = { id: 'b', url: 'about:blank', title: 'New page' };
const changed = { ...first, url: 'https://example.invalid/next#location', title: 'Next' };
const display = ({ url, title }) => ({ url, title, icon: 'globe' });

async function setup(t) {
  const h = await launch(t, project(t), 'test/browser-tabs-fixture');
  const call = (...args) => h.send({ type: 'command', id: 'test.browser', args });
  const run = (...args) => { call(...args); return h.message(); };
  const sync = (tabs, active) => h.send({ type: 'browserTabs', tabs, active });
  const action = async op => {
    const event = await h.next('browserTab');
    assert.equal(event.op, op);
    return event;
  };
  const attach = async (index, id) => {
    call('attach', index);
    const attach = await action('attach');
    assert.equal(attach.id, id);
    h.result(attach, true);
    const result = await h.message();
    assert.equal(result.ok, true);
    return result.session;
  };
  let sequence = 0;
  const send = async (session, method, params, sessionId) => {
    const id = ++sequence;
    const response = await run('send', session, { id, method, params, sessionId });
    assert.equal(response.ok, true);
    assert.equal(response.reply.id, id);
    return response.reply;
  };
  const stop = async () => {
    assert(!h.pendingTypes().includes('browserTab'));
    assert.doesNotMatch(await h.stop(), /private-credential/);
  };
  assert.deepEqual(await run('snapshot'), { ok: true, tabs: [], active: -1, events: [] });
  return { h, call, run, sync, action, attach, send, stop };
}

test('native snapshots open, update, focus and close stable browser tab objects', async t => {
  const { run, sync, stop } = await setup(t);
  sync([first, second], first.id);
  assert.deepEqual(await run('remember', 0), {
    ok: true, active: 0, remembered: 0, tabs: [display(first), display(second)],
    events: [['open', first.url], ['open', second.url], ['active', first.url]],
  });
  sync([first, second], first.id);
  assert.deepEqual((await run('snapshot')).events, []);
  sync([changed, second], second.id);
  assert.deepEqual(await run('snapshot'), {
    ok: true, active: 1, remembered: 0, tabs: [display(changed), display(second)],
    events: [['change', changed.url, changed.title], ['active', second.url]],
  });
  sync([changed, second]);
  assert.deepEqual((await run('snapshot')).events, [['active', null]]);
  sync([second], second.id);
  const next = await run('snapshot');
  assert.equal(next.remembered, -1);
  assert.deepEqual(next.events, [['close', changed.url], ['active', second.url]]);
  assert.equal((await run('close', 'remembered')).ok, false);
  assert.equal((await run('attach', 'remembered')).ok, false);
  sync([]);
  assert.deepEqual((await run('snapshot')).events, [['close', second.url], ['active', null]]);
  await stop();
});

test('browser open and close preserve native options, authority and newer navigation', async t => {
  const { h, call, run, sync, action, stop } = await setup(t);
  sync([second], second.id);
  await run('snapshot');
  call('open', first.url, { viewColumn: 2, background: true, preserveFocus: true });
  const open = await action('open');
  assert.deepEqual(open, {
    type: 'browserTab', requestId: open.requestId, op: 'open', url: first.url,
    viewColumn: 1, inactive: true, preserveFocus: true,
  });
  sync([second, first], second.id);
  sync([second, changed], second.id);
  h.result(open, first);
  assert.deepEqual(await h.message(), {
    ok: true, active: 0, opened: 1, tabs: [display(second), display(changed)],
    events: [['open', first.url], ['change', changed.url, changed.title]],
  });
  call('close', 1);
  const close = await action('close');
  assert.equal(close.id, first.id);
  sync([second], second.id);
  h.result(close, true);
  assert.deepEqual(await h.message(), {
    ok: true, active: 0, tabs: [display(second)], events: [['close', changed.url]],
  });
  call('close', 0);
  h.result(await action('close'), true);
  assert.equal((await h.message()).ok, false);
  call('open', 'about:blank', { viewColumn: -2 });
  const beside = await action('open');
  assert.equal(beside.viewColumn, -2);
  assert.equal(beside.inactive, false);
  assert.equal(beside.preserveFocus, false);
  h.result(beside, undefined, false);
  assert.equal((await h.message()).ok, false);
  call('open', 'http://example.invalid');
  const active = await action('open');
  assert.equal(active.viewColumn, undefined);
  assert.equal(active.url, 'http://example.invalid/');
  h.result(active, { ...first, id: 'absent' });
  const missing = await h.message();
  assert.equal(missing.ok, false);
  assert.deepEqual(missing.tabs, [display(second)]);
  assert.deepEqual(missing.events, []);
  await stop();
});

test('browser APIs reject unsupported, ambiguous or credential-bearing URLs before a native request', async t => {
  const { run, sync, stop } = await setup(t);
  const invalid = [
    '', 'file:///tmp/example', 'data:text/plain,example', 'about:blank#other', 'about:config',
    'javascript:void(0)', 'https:example.invalid', 'https:///example.invalid',
    'https://private-credential@example.invalid/', 'http://u:private-credential@example.invalid/',
    'https://@example.invalid/', 'https://example.invalid\\path', 'https://exam\nple.invalid',
  ];
  for (const url of invalid) {
    const result = await run('open', url);
    assert.equal(result.ok, false);
    assert.doesNotMatch(JSON.stringify(result), /private-credential/);
  }
  sync(invalid.map((url, i) => ({ id: String(i), url, title: 'private-credential' })), '2');
  assert.deepEqual(await run('snapshot'), { ok: true, active: -1, tabs: [], events: [] });
  await stop();
});

test('approved sessions expose one page and reject other targets, scripts and unsupported CDP commands', async t => {
  const { h, call, run, sync, action, attach, send, stop } = await setup(t);
  sync([first, second], second.id);
  call('attach', 0);
  h.result(await action('attach'), false);
  assert.equal((await h.message()).ok, false);
  const session = await attach(0, first.id);
  assert.equal(session, 0);
  const info = { targetId: first.id, type: 'page', title: first.title, url: first.url, attached: true, canAccessOpener: false };
  assert.deepEqual((await send(session, 'Target.getTargets')).result.targetInfos, [info]);
  assert.deepEqual((await send(session, 'Target.getTargets', { filter: [{ type: 'page', exclude: true }] })).result.targetInfos, []);
  assert.deepEqual((await send(session, 'Target.getTargetInfo', { targetId: first.id })).result.targetInfo, info);
  assert.equal((await send(session, 'Target.getTargetInfo', { targetId: second.id })).error.code, -32000);
  assert.equal((await send(session, 'Page.getFrameTree', {}, 'another-session')).error.code, -32000);
  assert.equal((await send(session, 'Target.getTargets', { filter: 'invalid' })).error.code, -32602);
  assert.equal((await send(session, 'Page.reload', { scriptToEvaluateOnLoad: 'private-credential' })).error.code, -32602);
  for (const method of ['Runtime.evaluate', 'Browser.getVersion', 'Target.attachToTarget', 'Page.navigate']) {
    const { error } = await send(session, method, { expression: 'private-credential' });
    assert.equal(error.code, -32601);
    assert.doesNotMatch(error.message, /private-credential/);
  }
  assert.equal((await run('send', session, { id: 'invalid', method: 'Page.enable' })).ok, false);
  assert.deepEqual((await run('closeSession', session)).events, [['detached', session]]);
  assert.deepEqual((await run('closeSession', session)).events, []);
  assert.equal((await run('send', session, { id: 1, method: 'Page.enable' })).ok, false);
  await stop();
});

test('frame events are scoped to enabled sessions and revoked on close', async t => {
  const { run, sync, attach, send, stop } = await setup(t);
  sync([first, second], first.id);
  const page = await attach(0, first.id);
  const quiet = await attach(0, first.id);
  const other = await attach(1, second.id);
  await send(page, 'Page.enable');
  await send(other, 'Page.enable');
  const frame = async () => (await send(page, 'Page.getFrameTree')).result.frameTree.frame;
  const before = await frame();
  assert.equal(before.url, first.url);
  assert.equal(before.securityOrigin, 'https://example.invalid');
  sync([{ ...first, title: 'New title' }, second], first.id);
  assert.deepEqual((await run('snapshot')).events, [['change', first.url, 'New title']]);
  assert.equal((await send(page, 'Target.getTargetInfo')).result.targetInfo.title, 'New title');
  sync([changed, second], first.id);
  const { events } = await run('snapshot');
  assert.deepEqual(events[0], ['change', changed.url, changed.title]);
  const after = await frame();
  assert.equal(after.id, before.id);
  assert.notEqual(after.loaderId, before.loaderId);
  assert.equal(after.url + after.urlFragment, changed.url);
  assert.deepEqual(events.slice(1), [
    ['cdp', page, { method: 'Page.frameNavigated', params: { frame: after, type: 'Navigation' } }],
  ]);
  await send(page, 'Page.disable');
  sync([first, second], first.id);
  assert.deepEqual((await run('snapshot')).events, [['change', first.url, first.title]]);
  sync([second], second.id);
  assert.deepEqual((await run('snapshot')).events, [
    ['detached', page], ['detached', quiet], ['close', first.url], ['active', second.url],
  ]);
  assert.equal((await run('send', page, { id: 100, method: 'Target.getTargets' })).ok, false);
  assert.equal((await send(other, 'Target.getTargetInfo')).result.targetInfo.targetId, second.id);
  await stop();
});

test('only approved reload and focus operations reach the native tab and late replies cannot revive sessions', async t => {
  const { h, call, run, sync, action, attach, stop } = await setup(t);
  sync([first, second], second.id);
  const session = await attach(0, first.id);
  call('send', session, { id: 11, method: 'Page.bringToFront' });
  const focus = await action('focus');
  assert.deepEqual(focus, { type: 'browserTab', op: 'focus', id: first.id, requestId: focus.requestId });
  sync([first, second], first.id);
  h.result(focus, true);
  const focused = await h.message();
  assert.equal(focused.active, 0);
  assert.deepEqual(focused.reply, { id: 11, result: {} });
  for (const allowed of [false, true]) {
    call('send', session, { id: 12, method: 'Page.reload' });
    const reload = await action('reload');
    assert.deepEqual(reload, { type: 'browserTab', op: 'reload', id: first.id, requestId: reload.requestId });
    h.result(reload, allowed, allowed);
    const reply = (await h.message()).reply;
    if (allowed) assert.deepEqual(reply, { id: 12, result: {} });
    else assert.equal(reply.error.code, -32000);
  }
  call('send', session, { id: 13, method: 'Page.reload' });
  const stale = await action('reload');
  sync([second], second.id);
  const interrupted = await h.message();
  assert.equal(interrupted.ok, false);
  assert.match(interrupted.error, /closed/);
  h.result(stale, true);
  assert.deepEqual((await run('snapshot')).events.filter(event => event[0] === 'cdp'), []);
  await stop();
});

test('navigation and close invalidate pending session approvals even with stale affirmative replies', async t => {
  const { h, call, run, sync, action, attach, stop } = await setup(t);
  sync([first], first.id);
  await run('remember', 0);
  call('attach', 0);
  const stale = await action('attach');
  sync([changed], first.id);
  assert.equal((await h.message()).ok, false);
  h.result(stale, true);
  assert.equal(await attach(0, first.id), 0);
  call('attach', 0);
  const closed = await action('attach');
  sync([]);
  assert.equal((await h.message()).ok, false);
  h.result(closed, true);
  sync([first], first.id);
  const removed = await run('snapshot');
  assert.deepEqual(removed.tabs, []);
  assert.equal(removed.remembered, -1);
  assert.equal((await run('attach', 'remembered')).ok, false);
  await stop();
});
