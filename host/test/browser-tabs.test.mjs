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
  const info = { targetId: first.id, type: 'page', title: first.title, url: first.url, attached: true, canAccessOpener: false, vscodeBrowserViewId: first.id };
  assert.deepEqual((await send(session, 'Target.getTargets')).result.targetInfos, [info]);
  assert.equal((await send(session, 'Target.getTargetInfo')).result.targetInfo.type, 'browser');
  assert.equal((await send(session, 'Browser.getVersion')).result.product, 'Code GPUI');
  assert.deepEqual((await send(session, 'Target.getTargetInfo', { targetId: first.id })).result.targetInfo, info);
  assert.equal((await send(session, 'Target.getTargetInfo', { targetId: second.id })).error.code, -32000);
  assert.match((await send(session, 'Page.getFrameTree', {}, 'another-session')).error.message, /Session not found/);
  assert.equal((await send(session, 'Target.attachToTarget', { targetId: first.id })).error.code, -32602);
  assert.equal((await send(session, 'Page.reload', { scriptToEvaluateOnLoad: 'private-credential' })).error.code, -32602);
  for (const method of ['Runtime.evaluate', 'Browser.crash', 'Target.exposeDevToolsProtocol', 'Page.navigate']) {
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

test('a session of a page that can only be read has the same reader behind a connection', async t => {
  const { run, sync, attach, send, stop } = await setup(t);
  sync([first], first.id);
  const session = await attach(0, first.id);
  const { sessionId } = (await send(session, 'Target.attachToTarget', { targetId: first.id, flatten: true })).result;
  assert.equal((await send(session, 'Page.getFrameTree', {}, sessionId)).result.frameTree.frame.url, first.url);
  assert.equal((await send(session, 'Runtime.evaluate', { expression: '1' }, sessionId)).error.code, -32601);
  await send(session, 'Page.enable', {}, sessionId);
  sync([changed], first.id);
  const { events } = await run('snapshot');
  assert.deepEqual(events.slice(1).map(([, , { method, sessionId }]) => [method, sessionId]), [['Page.frameNavigated', sessionId]]);
  assert.deepEqual((await send(session, 'Target.detachFromTarget', { sessionId })).result, {});
  assert.match((await send(session, 'Page.enable', {}, sessionId)).error.message, /Session not found/);
  await stop();
});

test('with developer tools a session reaches the page, its workers and tabs of its own', async t => {
  const { h, call, run, sync, action, send, stop } = await setup(t);
  const line = async (number, id) => {
    const request = await action('tools');
    assert.deepEqual([request.id, request.line], [id, number]);
    h.result(request, true);
  };
  const said = (line, message) => h.send({ type: 'browserTools', line, message });
  const asked = async (line, method, params = {}, sessionId) => {
    const { type, ...event } = await h.next('browserTools'), { id } = event.message;
    assert.deepEqual(event, { line, message: { id, method, params, ...sessionId && { sessionId } } });
    return result => said(line, { id, result });
  };
  const ends = async line => assert.deepEqual(await h.next('browserTools'), { type: 'browserTools', line });
  const meet = async (number, tab, targetId) => {
    await line(number, tab.id);
    (await asked(number, 'Target.getTargetInfo'))({ targetInfo: { targetId, type: 'page', title: '', url: tab.url, browserContextId: 'home' } });
  };
  sync([first], first.id);
  call('attach', 0);
  h.result(await action('attach'), 'tools');
  await meet(1, first, 'P');
  (await asked(1, 'Browser.getVersion'))({ product: 'Edg/1' });
  await ends(1);
  const { session } = await h.message();
  assert.equal((await send(session, 'Browser.getVersion')).result.product, 'Edg/1');
  assert.deepEqual((await send(session, 'Target.getTargets')).result.targetInfos.map(info => [info.targetId, info.title, info.vscodeBrowserViewId]),
    [['P', first.title, first.id]]);
  const events = list => list.filter(([type, , message]) => type === 'cdp' && message.method).map(([, , { method, params, sessionId }]) => [method, params, sessionId]);

  call('send', session, { id: 100, method: 'Target.attachToTarget', params: { targetId: 'P', flatten: true } });
  await line(2, first.id);
  const joined = await h.message(), { sessionId } = joined.reply.result;
  assert.deepEqual(events(joined.events).map(([method, params]) => [method, params.sessionId]), [['Target.attachedToTarget', sessionId]]);
  call('send', session, { id: 101, method: 'Runtime.evaluate', params: { expression: '1' }, sessionId });
  (await asked(2, 'Runtime.evaluate', { expression: '1' }))({ result: { value: 1 } });
  assert.deepEqual((await h.message()).reply, { id: 101, result: { result: { value: 1 } }, sessionId });

  // Events of the page and of a worker in it.
  said(2, { method: 'Runtime.consoleAPICalled', params: { type: 'log' } });
  said(2, { method: 'Target.attachedToTarget', params: { sessionId: 'W', targetInfo: { targetId: 'w', type: 'worker', url: '', title: '' }, waitingForDebugger: true } });
  said(2, { method: 'Debugger.paused', params: {}, sessionId: 'W' });
  const seen = events((await run('snapshot')).events);
  assert.deepEqual(seen.map(([method, , id]) => [method, id]),
    [['Runtime.consoleAPICalled', sessionId], ['Target.attachedToTarget', sessionId], ['Debugger.paused', 'W']]);
  assert.equal(seen[1][1].waitingForDebugger, true);
  call('send', session, { id: 102, method: 'Runtime.runIfWaitingForDebugger', sessionId: 'W' });
  (await asked(2, 'Runtime.runIfWaitingForDebugger', {}, 'W'))({});
  assert.deepEqual((await h.message()).reply, { id: 102, result: {}, sessionId: 'W' });

  // A tab that the session opens belongs to it, and it goes on without the first.
  call('send', session, { id: 103, method: 'Target.createTarget', params: { url: 'https://example.invalid/more' } });
  const open = await action('open'), more = { id: 'c', url: 'https://example.invalid/more', title: 'More' };
  assert.equal(open.own, true);
  sync([first, more], first.id);
  h.result(open, more);
  await meet(3, more, 'M');
  await ends(3);
  assert.deepEqual((await h.message()).reply.result, { targetId: 'M' });
  sync([more], more.id);
  assert.deepEqual((await run('snapshot')).events.filter(([type]) => type === 'detached'), []);
  assert.deepEqual((await send(session, 'Target.getTargets')).result.targetInfos.map(info => info.targetId), ['M']);
  sync([]);
  assert.deepEqual((await run('snapshot')).events.filter(([type]) => type === 'detached'), [['detached', session]]);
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
  assert.equal((await send(page, 'Target.getTargetInfo', { targetId: first.id })).result.targetInfo.title, 'New title');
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
  assert.equal((await send(other, 'Target.getTargets')).result.targetInfos[0].targetId, second.id);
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

test('DOM requests become typed queries for the approved site', async t => {
  const { h, call, sync, action, attach, stop } = await setup(t);
  sync([first, second], first.id);
  const session = await attach(0, first.id);
  let id = 0;
  const local = async (method, params) => {
    call('send', session, { id: ++id, method, params });
    const report = await h.message();
    assert.equal(report.reply.id, id);
    return report.reply;
  };
  const query = async (method, params, expected, value, ok = true) => {
    call('send', session, { id: ++id, method, params });
    let { requestId, ...request } = await action('inspect');
    // The session also waits for changes, which another test looks at.
    while (['changes', 'unwatch'].includes(request.query.op)) ({ requestId, ...request } = await action('inspect'));
    assert.deepEqual(request, {
      type: 'browserTab', op: 'inspect', id: first.id, origin: 'https://example.invalid', query: expected,
    });
    h.result({ requestId }, value, ok);
    const { reply, events } = await h.message();
    assert.equal(reply.id, id);
    return { ...reply, events };
  };
  const stale = { code: -32000, message: 'Document needs to be requested first' };
  assert.deepEqual((await local('DOM.getAttributes', { nodeId: 1 })).error, stale);
  assert.deepEqual((await local('DOM.disable')).error, { code: -32000, message: "DOM agent hasn't been enabled" });
  const root = { nodeId: 1, nodeName: '#document' };
  const document = { op: 'document', depth: 2, whitespace: false, session: 1, turn: 1 };
  assert.deepEqual((await query('DOM.getDocument', undefined, document, { value: { token: 'one', root } })).result, { root });
  const node = { document: 'one', node: 4 };
  const child = { nodeId: 5, parentId: 4 };
  const pushed = await query('DOM.requestChildNodes', { nodeId: 4 },
    { ...node, op: 'children', depth: 1, whitespace: false, session: 1 }, { value: [child] });
  assert.deepEqual(pushed.result, {});
  assert.deepEqual(pushed.events.map(event => event[2]), [
    { method: 'DOM.setChildNodes', params: { parentId: 4, nodes: [child] } }, { id, result: {} },
  ]);
  const text = await query('DOM.requestChildNodes', { nodeId: 4, depth: -1, pierce: false },
    { ...node, op: 'children', depth: -1, whitespace: false, session: 1 }, { value: null });
  assert.equal(text.events.length, 1);
  for (const [method, params, expected, value, result] of [
    ['DOM.describeNode', { backendNodeId: 4 }, { op: 'describe', depth: 0, whitespace: false, session: 1 }, child, { node: child }],
    ['DOM.getAttributes', { nodeId: 4 }, { op: 'attributes' }, ['id', 'a'], { attributes: ['id', 'a'] }],
    ['DOM.getOuterHTML', { nodeId: 4 }, { op: 'html' }, '<b></b>', { outerHTML: '<b></b>' }],
    ['DOM.querySelector', { nodeId: 4, selector: 'b' }, { op: 'select', selector: 'b', all: false, session: 1 }, [7], { nodeId: 7 }],
    ['DOM.querySelector', { nodeId: 4, selector: 'i' }, { op: 'select', selector: 'i', all: false, session: 1 }, [], { nodeId: 0 }],
    ['DOM.getBoxModel', { nodeId: 4 }, { op: 'measure', quads: false }, { model: { width: 9 } }, { model: { width: 9 } }],
    ['DOM.getContentQuads', { backendNodeId: 4 }, { op: 'measure', quads: true }, { quads: [] }, { quads: [] }],
    ['DOM.querySelectorAll', { nodeId: 4, selector: '*' }, { op: 'select', selector: '*', all: true, session: 1 }, [7, 8], { nodeIds: [7, 8] }],
  ]) assert.deepEqual((await query(method, params, { ...node, ...expected }, { value })).result, result, method);
  for (const [reason, message] of [
    ['node', /Could not find node/], ['stale', /requested first/], ['origin', /Start a new session/],
    ['kind', /not an Element/], ['box', /box model/], ['quads', /content quads/], ['large', /too large/], ['private-credential', /could not be inspected/],
    ['constructor', /could not be inspected/],
  ]) {
    const { error } = await query('DOM.getAttributes', { nodeId: 4 }, { ...node, op: 'attributes' }, { error: reason });
    assert.equal(error.code, -32000);
    assert.match(error.message, message);
  }
  assert.match((await query('DOM.getOuterHTML', { nodeId: 4 }, { ...node, op: 'html' }, undefined, false)).error.message, /could not/);
  assert.deepEqual((await local('DOM.enable', { includeWhitespace: 'all' })).result, {});
  await query('DOM.getDocument', { depth: -1 }, { op: 'document', depth: -1, whitespace: true, session: 1, turn: 2 }, { value: { token: 'two', root } });
  await query('DOM.getAttributes', { nodeId: 4 }, { ...node, document: 'two', op: 'attributes' }, { value: [] });
  assert.deepEqual((await local('DOM.disable')).result, {});
  assert.deepEqual((await action('inspect')).query, { op: 'unwatch', document: 'two', session: 1, turn: 2 });
  assert.deepEqual((await local('DOM.getOuterHTML', { nodeId: 4 })).error, stale);
  await stop();
});

test('a session hears of changes until it stops or the document goes', async t => {
  const { h, call, run, sync, action, attach, send, stop } = await setup(t);
  sync([first], first.id);
  await attach(0, first.id);
  const session = await attach(0, first.id);
  let turn = 0;
  const start = async token => {
    turn++;
    call('send', session, { id: 1, method: 'DOM.getDocument' });
    const request = await action('inspect');
    assert.deepEqual(request.query, { op: 'document', depth: 2, whitespace: false, session: 2, turn });
    h.result(request, { value: { token, root: { nodeId: 1 } } });
    assert.deepEqual((await h.message()).reply.result, { root: { nodeId: 1 } });
  };
  const changes = async document => {
    const request = await action('inspect');
    assert.deepEqual(request.query, { op: 'changes', document, session: 2, turn });
    return request;
  };
  const events = async () => (await run('snapshot')).events.map(event => event[2]);
  const event = { method: 'DOM.attributeRemoved', params: { nodeId: 3, name: 'title' } };
  await start('one');
  h.result(await changes('one'), { value: [event, event] });
  // It asks again at once, also if nothing changed for a while.
  h.result(await changes('one'), { value: [] });
  let waiting = await changes('one');
  assert.deepEqual(await events(), [event, event]);
  // Another request for the document takes the place of the first.
  await start('two');
  const second = await changes('two');
  h.result(waiting, { value: [event] });
  assert.deepEqual(await events(), []);
  // The same document again: the number tells the page whose changes it notes.
  await start('two');
  const third = await changes('two');
  h.result(second, { error: 'stale' });
  assert.deepEqual(await events(), []);
  // Too many changes: the client has to look at all of the page again.
  h.result(third, { error: 'large' });
  assert.deepEqual(await events(), [{ method: 'DOM.documentUpdated', params: {} }]);
  assert.match((await send(session, 'DOM.getAttributes', { nodeId: 1 })).error.message, /requested first/);
  await start('three');
  waiting = await changes('three');
  assert.deepEqual((await send(session, 'DOM.disable')).result, {});
  assert.deepEqual((await action('inspect')).query, { op: 'unwatch', document: 'three', session: 2, turn });
  h.result(waiting, { value: [event] });
  assert.deepEqual(await events(), []);
  await stop();
});

test('DOM requests reject scripts, frames and ambiguous nodes before reaching the page', async t => {
  const { sync, attach, send, stop } = await setup(t);
  sync([second], second.id);
  const session = await attach(0, second.id);
  for (const [method, params] of [
    ['DOM.getDocument', { pierce: true }], ['DOM.getDocument', { depth: -2 }], ['DOM.getDocument', { depth: 1.5 }],
    ['DOM.getDocument', { depth: '1' }], ['DOM.enable', { includeWhitespace: 'some' }], ['DOM.getAttributes', {}],
    ['DOM.getAttributes', { nodeId: -1 }], ['DOM.getAttributes', { nodeId: 2 ** 31 }], ['DOM.getAttributes', { backendNodeId: 1 }],
    ['DOM.describeNode', { nodeId: 1, backendNodeId: 1 }], ['DOM.getOuterHTML', { objectId: 'private-credential' }],
    ['DOM.querySelector', { nodeId: 1 }], ['DOM.querySelector', { nodeId: 1, selector: 'a'.repeat(4097) }],
    ['DOM.querySelectorAll', { nodeId: 1, selector: '\ud800' }],
  ]) assert.equal((await send(session, method, params)).error.code, -32602, method + JSON.stringify(params).slice(0, 80));
  assert.equal((await send(session, 'DOM.describeNode', {})).error.code, -32000);
  for (const method of ['DOM.setOuterHTML', 'DOM.setAttributeValue', 'DOM.removeNode', 'DOM.resolveNode', 'DOM.toString', 'constructor']) {
    assert.equal((await send(session, method, { nodeId: 1 })).error.code, -32601, method);
  }
  await stop();
});

test('document updates reach enabled sessions on reload and a pending query ends with its session', async t => {
  const { h, call, run, sync, action, attach, send, stop } = await setup(t);
  const load = (tab, loads) => ({ ...tab, loads });
  sync([load(first, 1)], first.id);
  const page = await attach(0, first.id);
  await attach(0, first.id);
  await send(page, 'DOM.enable');
  sync([load(first, 1)], first.id);
  assert.deepEqual((await run('snapshot')).events, []);
  sync([load(first, 2)], first.id);
  assert.deepEqual((await run('snapshot')).events, [['cdp', page, { method: 'DOM.documentUpdated', params: {} }]]);
  await send(page, 'DOM.disable');
  sync([load(first, 3)], first.id);
  assert.deepEqual((await run('snapshot')).events, []);
  // The approval names a site, so it does not follow the tab to another one.
  const elsewhere = { ...first, url: 'https://other.invalid/' };
  sync([load(elsewhere, 4)], first.id);
  await run('snapshot');
  call('send', page, { id: 50, method: 'DOM.getDocument' });
  const query = await action('inspect');
  assert.equal(query.origin, 'https://example.invalid');
  sync([]);
  const interrupted = await h.message();
  assert.equal(interrupted.ok, false);
  assert.match(interrupted.error, /closed/);
  h.result(query, { value: { token: 'late', root: { nodeName: 'private-credential' } } });
  assert.deepEqual((await run('snapshot')).events.filter(event => event[0] === 'cdp'), []);
  await stop();
});
