import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, project } from './helpers.mjs';
import { exceptionInfo } from '../src/debug/exception-info.mjs';

async function setup(t, { supported = true, pair = false } = {}) {
  const p = project(t);
  const configurations = ['Front', 'Back'].map(name => ({
    name, type: 'inline', request: 'launch', program: p.path,
    exceptionCaps: { supportsExceptionInfoRequest: supported },
  }));
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/launch.json'), JSON.stringify({
    configurations, compounds: [{ name: 'Pair', configurations: ['Front', 'Back'] }],
  }));
  const h = await launch(t, p, resolve('test/inline-debug'));
  const history = [];
  const action = (action, fields) => h.send({ type: 'debug', action, ...fields });
  const emit = (command, args) => h.send({ type: 'command', id: 'inline.loaded', args: [command, args] });
  const requests = async () => { h.command('inline.infoRequests'); return (await h.message()).requests; };
  const until = async (kind, matches = () => true) => {
    for (;;) {
      const { update } = await h.next('debug');
      history.push(update);
      if (update.kind === kind && matches(update)) return update;
    }
  };
  const pause = async (options = {}) => {
    emit('stopWithInfo', { event: { threadId: 3, text: 'Event message' }, ...options });
    return until('state', u => u.status === 'paused');
  };
  const resume = async () => {
    action('continue');
    const result = await until('state', u => u.status === 'running');
    assert.equal(result.exception, undefined);
  };
  const finish = async () => {
    h.command('inline.finishInfo');
    await until('output', u => u.text.includes('requests drained'));
  };
  action('start', { browses: true });
  h.result(await h.next('pick'), pair ? 2 : 0);
  const { sessions } = await until('sessions', u => u.sessions.every(s => s.status === 'running'));
  return { h, sessions, action, emit, until, history, requests, pause, resume, finish };
}

test('the stopping thread owns exception details even after a frame selection and a late reply', async t => {
  const { h, sessions, action, until, requests, pause, resume, history, finish } = await setup(t);
  const state = await pause({ delay: true });
  const fallback = await until('exceptionInfo');
  assert.equal(fallback.info.description, 'Event message');
  assert.equal(fallback.stop, state.exception);
  await until('variables', u => u.parent === 1);
  action('frame', { id: 1 });
  await until('stack', u => u.selected === 1);
  await finish();
  const details = history.find(u => u.kind === 'exceptionInfo' && u.info.exceptionId);
  assert.equal(details.stop, fallback.stop);
  assert.equal(details.session, sessions[0].id);
  assert.equal(details.info.exceptionId, 'QueryError');
  assert.equal(details.info.breakMode, 'userUnhandled');
  assert.equal(details.info.description, 'Unable to load the selected record');
  assert.deepEqual(details.info.details.map(d => d.depth), [0, 1, 2]);
  assert.equal(details.info.details[0].fullTypeName, 'app.QueryError');
  assert.equal(details.info.details[0].evaluateName, '$exception');
  assert.match(details.info.details[0].stackTrace, /query.ts:24\)\nat run/);
  assert.equal(details.info.details[2].message, 'Timed out after 5s');
  assert.deepEqual(await requests(), [{ threadId: 3 }]);
  await resume();
  await h.stop();
});

test('unsupported adapters and ordinary stops show no fabricated details and never receive exceptionInfo', async t => {
  const { h, until, requests, pause, resume, history } = await setup(t, { supported: false });
  await pause({ event: { threadId: 1, description: 'Uncaught error' } });
  assert.equal((await until('exceptionInfo')).info.description, 'Uncaught error');
  await until('stack');
  await resume();
  const step = await pause({ event: { threadId: 1, reason: 'step' } });
  assert.equal(step.exception, undefined);
  await until('stack');
  assert.deepEqual(await requests(), []);
  assert.equal(history.filter(u => u.kind === 'exceptionInfo').length, 1);
  await h.stop();
});

test('rejected requests preserve event text and leave the paused stack and continue available', async t => {
  const { h, until, requests, pause, resume } = await setup(t);
  for (const options of [{ reject: true }, { empty: true }]) {
    await pause({ ...options, event: { text: 'Fallback' } });
    const { info } = await until('exceptionInfo', u => !!u.info.error);
    assert.equal(info.description, 'Fallback');
    assert.match(info.error, options.reject ? /expired/ : /No exception details/);
    await resume();
  }
  assert.deepEqual(await requests(), [{ threadId: 17 }, { threadId: 17 }]);
  await h.stop();
});

test('reused thread IDs do not let a prior exception overwrite a newer stop after continue', async t => {
  const { h, until, history, pause, resume, finish } = await setup(t);
  const old = await pause({ delay: true, name: 'Obsolete' });
  await until('stack');
  await resume();
  const current = await pause({ name: 'Latest' });
  assert.notEqual(current.exception, old.exception);
  const result = await until('exceptionInfo', u => u.info.exceptionId === 'Latest');
  assert.equal(result.stop, current.exception);
  await finish();
  assert.equal(history.some(u => u.info?.exceptionId === 'Obsolete'), false);
  await h.stop();
});

test('background replies remain cached on their own compound member and cannot overwrite the active exception', async t => {
  const { h, action, sessions: [front, back], until, requests, history, pause } = await setup(t, { pair: true });
  await pause({ delay: true, name: 'FrontError' });
  await until('stack');
  action('focus', { id: back.id });
  await until('state', u => u.name === 'Back');
  await pause({ name: 'BackError' });
  const second = await until('exceptionInfo', u => u.info.exceptionId === 'BackError');
  assert.equal(second.session, back.id);
  h.send({ type: 'command', id: 'inline.finishInfo', args: [true] });
  await until('output', u => u.text.includes('requests drained'));
  assert.equal(history.some(u => u.info?.exceptionId === 'FrontError'), false);
  action('focus', { id: front.id });
  const first = await until('exceptionInfo', u => u.info.exceptionId === 'FrontError');
  assert.equal(first.session, front.id);
  assert.deepEqual(await requests(), [{ threadId: 3 }]);
  action('stop');
  const again = await until('exceptionInfo', u => u.session === back.id);
  assert.deepEqual(again.info, second.info);
  await h.stop();
});

test('capability gain requests details once, while capability loss invalidates an outstanding response', async t => {
  const { h, emit, until, history, pause, finish, requests } = await setup(t, { supported: false });
  await pause({ name: 'Revoked', delay: true });
  await until('stack');
  emit('exceptionCaps', { supportsExceptionInfoRequest: true });
  await until('output', u => u.text.includes('details pending'));
  emit('exceptionCaps', { supportsExceptionInfoRequest: true });
  emit('exceptionCaps', { supportsExceptionInfoRequest: false });
  await until('exceptionInfo', u => u.info.description === 'Event message');
  await finish();
  assert.deepEqual(await requests(), [{ threadId: 3 }]);
  assert.equal(history.some(u => u.info?.exceptionId === 'Revoked'), false);
  await h.stop();
});

test('oversized or malformed nested adapter details are bounded and remain plain text', () => {
  const details = { typeName: 'Root', message: 123, evaluateName: 'danger()' };
  let parent = details;
  for (let i = 0; i < 100; i++) {
    const child = { typeName: 'Child ' + i };
    parent.innerException = [child];
    parent = child;
  }
  const deep = exceptionInfo({}, { details });
  assert.equal(deep.truncated, true);
  assert.equal(deep.details.length, 9);
  assert.equal(deep.details[0].evaluateName, 'danger()');
  assert.equal(deep.details[0].message, undefined);
  const wide = exceptionInfo({}, { details: { innerException: Array(200).fill({ typeName: 'Error' }) } });
  assert.equal(wide.details.length, 64);
  assert.equal(wide.truncated, true);
  const huge = exceptionInfo({}, { details: { stackTrace: 'x'.repeat(65535) + '😀' } });
  assert.equal(huge.truncated, true);
  assert.equal(huge.details[0].stackTrace.length, 65536);
  assert.equal(huge.details[0].stackTrace.isWellFormed(), true);
});

test('a non-exception stop supersedes a pending request without needing an intervening continued event', async t => {
  const { h, pause, until, finish, history, requests } = await setup(t);
  await pause({ name: 'OldError', delay: true });
  await until('stack');
  const state = await pause({ event: { reason: 'breakpoint', threadId: 3 } });
  assert.equal(state.exception, undefined);
  await until('stack');
  await finish();
  assert.equal(history.filter(u => u.kind === 'exceptionInfo').length, 1);
  assert.deepEqual(await requests(), [{ threadId: 3 }]);
  await h.stop();
});

test('a frame change during continue cannot keep a stale paused exception alive', async t => {
  const { h, action, emit, pause, until, finish, history } = await setup(t);
  await pause({ delay: true, holdContinue: true });
  await until('stack');
  action('continue');
  await until('output', u => u.text === 'Continue pending');
  action('frame', { id: 1 });
  await until('stack', u => u.selected === 1);
  emit('finishContinue');
  const resumed = await until('state', u => u.status === 'running');
  assert.equal(resumed.exception, undefined);
  await finish();
  assert.equal(history.filter(u => u.kind === 'exceptionInfo').length, 1);
  await h.stop();
});
