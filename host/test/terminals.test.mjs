import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/terminal-fixture');
const windows = process.platform === 'win32';
const shell = windows ? process.env.ComSpec || 'cmd.exe' : '/bin/cat';
async function next(h, op) {
  const { event } = await h.next('terminal');
  assert.equal(event.op, op);
  return event;
}

test('CustomExecution callbacks use their upstream task ID, finish with output and run again by handle', async t => {
  const h = await launch(t, project(t), fixture);
  for (const fromExtension of [false, true]) {
    if (fromExtension) h.command('fixture.customTask');
    else {
      h.send({ type: 'task', op: 'pick' });
      await h.take('sample-pty');
      await h.take(0);
    }
    const confirm = await h.next('taskConfirm');
    assert.equal(confirm.name, 'Custom');
    assert.match(confirm.definition, /sample-pty/);
    h.result(confirm, true);
    assert.equal((await h.next('task')).event.op, 'started');
    assert.deepEqual(await h.message(), { opened: 'Custom' });
    assert.match((await h.next('task')).event.text, /Task output/);
    assert.deepEqual(await h.message(), { closed: 'Custom', code: 4 });
    assert.deepEqual((await h.next('task')).event, { op: 'ended', run: confirm.run, code: 4, cancelled: false });
  }
  await h.stop();
});

test('Extension pseudoterminal creation, early show/sendText, input, resize and disposal', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('fixture.pty');
  const opened = await next(h, 'open');
  const { id } = opened;
  assert.equal(opened.custom, true);
  assert.equal((await next(h, 'show')).preserveFocus, true);
  assert.deepEqual(await h.message(), { opened: 'Virtual' });
  let text = '';
  while (!text.includes('input echo')) text += (await next(h, 'data')).text;
  assert.match(text, /Ready/);
  h.send({ type: 'terminal', id, op: 'select' });
  h.send({ type: 'terminal', id, op: 'resize', columns: 115, rows: 40 });
  h.send({ type: 'terminal', id, op: 'input', text: 'native' });
  while (!text.includes('input native')) text += (await next(h, 'data')).text;
  assert.match(text, /size 115x40/);
  h.command('fixture.dispose');
  assert.equal((await next(h, 'close')).id, id);
  assert.deepEqual(await h.message(), { closed: 'Virtual' });
  await h.stop();
});

test('Process terminal delegates its PTY to the workbench and forwards PID, input and exit', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  h.command('fixture.shell');
  const opened = await next(h, 'open');
  assert.equal(opened.custom, false);
  assert.equal(opened.shell, shell);
  assert.deepEqual(opened.args, windows ? ['/d', '/q'] : []);
  assert.equal(opened.cwd, p.root);
  assert.equal(opened.env.TEST_GPUI, 'yes');
  assert.equal((await next(h, 'show')).preserveFocus, false);
  assert.equal((await next(h, 'input')).text, windows ? 'echo hello\r' : 'hello\r');
  assert.deepEqual(await h.message(), { opened: 'Shell' });
  h.send({ type: 'terminal', op: 'pid', id: opened.id, pid: 12345 });
  assert.deepEqual(await h.message(), { pid: 12345 });
  h.send({ type: 'terminal', op: 'exit', id: opened.id, code: 7 });
  assert.equal((await next(h, 'close')).id, opened.id);
  assert.deepEqual(await h.message(), { closed: 'Shell', code: 7 });
  await h.stop();
});

test('Environment collections affect only new non-strict process terminals within scope', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  for (const [strict, cwd, expected] of [
    [false, p.root, { TEST_GPUI: 'base-appended', TEST_SCOPED: 'workspace' }],
    [true, p.root, { TEST_GPUI: 'base' }],
    [false, p.dir, { TEST_GPUI: 'base-appended' }],
  ]) {
    h.send({ type: 'command', id: 'fixture.env', args: [strict, cwd] });
    assert.deepEqual((await next(h, 'open')).env, expected);
    await next(h, 'show');
  }
  await h.stop();
});

test('Cancelling an extension-created CustomExecution closes the pseudoterminal and finishes the task', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('fixture.watch');
  const confirm = await h.next('taskConfirm');
  h.result(confirm, true);
  assert.equal((await h.next('task')).event.op, 'started');
  assert.deepEqual(await h.message(), { opened: 'Watch' });
  assert.match((await h.next('task')).event.text, /Watching/);
  h.send({ type: 'task', op: 'stop' });
  assert.deepEqual(await h.message(), { closed: 'Watch' });
  assert.deepEqual((await h.next('task')).event, { op: 'ended', run: confirm.run, cancelled: true });
  await h.stop();
});

const profileFixture = resolve('test/profile-fixture');
const newWithProfile = 'workbench.action.terminal.newWithProfile';

// The window has the list of all profiles.
const start = (h, id, more) => h.send({
  type: 'command', id: newWithProfile, args: [{ id, extension: 'gpui.profile-fixture', ...more }],
});

test('the window gets the profiles of extensions, activates on demand, reveals and interacts with a PTY', async t => {
  const h = await launch(t, project(t), profileFixture);
  const { profiles } = await h.next('terminalProfiles');
  assert.deepEqual(profiles, [
    { id: 'fixture.virtual', label: 'Virtual Profile', owner: 'gpui.profile-fixture', icon: 'star', color: 'terminal.ansiGreen' },
    { id: 'fixture.process', label: 'Process Profile', owner: 'gpui.profile-fixture' },
  ]);
  // Without a profile the window shows its list.
  h.command(newWithProfile);
  const list = await h.next('nativeCommand');
  assert.equal(list.id, newWithProfile);
  assert.equal(list.arg.sought, true);
  h.result(list);
  start(h, 'fixture.virtual', { cwd: 'file:///nowhere' });
  const opened = await next(h, 'open');
  assert.equal(opened.name, 'Profile PTY');
  assert.equal(opened.custom, true);
  assert.deepEqual(await next(h, 'show'), { id: opened.id, op: 'show', preserveFocus: false });
  assert.match((await next(h, 'data')).text, /Profile ready/);
  h.send({ type: 'terminal', op: 'input', id: opened.id, text: 'x' });
  assert.match((await next(h, 'data')).text, /key x/);
  h.send({ type: 'terminal', op: 'close', id: opened.id });
  assert.equal((await next(h, 'close')).id, opened.id);
  await h.stop();
});

test('Process profile supplies launch options and reveals its own terminal', async t => {
  const p = project(t);
  const h = await launch(t, p, profileFixture);
  // Its place and its folder are those of the window.
  start(h, 'fixture.process', { location: 'beside', cwd: String(pathToFileURL(p.dir)) });
  const opened = await next(h, 'open');
  assert.deepEqual([opened.editor.column, opened.cwd], [-2, p.dir]);
  assert.equal(opened.custom, false);
  assert.equal(opened.shell, shell);
  assert.deepEqual(opened.args, windows ? ['/d'] : ['-u']);
  assert.deepEqual(opened.env, { TEST_PROFILE: 'active' });
  assert.equal(opened.message, 'Profile process ready\r\n');
  assert.equal((await next(h, 'show')).id, opened.id);
  start(h, 'fixture.process', { location: 'view', beside: { id: opened.id, own: false } });
  const second = await next(h, 'open');
  assert.deepEqual([second.parentId, second.editor, second.cwd], [opened.id, undefined, p.root]);
  await next(h, 'show');
  // Those of the user have their own numbers.
  h.send({ type: 'terminal', op: 'shellOpened', id: 7, own: true, name: 'bash', args: [], cwd: p.root });
  start(h, 'fixture.process', { location: 'view', beside: { id: 7, own: true } });
  const third = await next(h, 'open');
  assert.deepEqual([third.parentId, third.parentOwn], [7, true]);
  await h.stop();
});

test('Terminal links retain upstream identity, filter invalid ranges and discard stale activations', async t => {
  const h = await launch(t, project(t), profileFixture);
  start(h, 'fixture.virtual');
  const { id } = await next(h, 'open');
  await next(h, 'show');
  await next(h, 'data');
  h.command('fixture.profileLinks');
  assert.deepEqual(await next(h, 'linkProvider'), { op: 'linkProvider', id, enabled: true });
  const line = '🎯 issue 42';
  h.send({ type: 'terminal', id, op: 'links', line, session: 2 });
  const result = await next(h, 'links');
  assert.equal(result.session, 2);
  const link = result.links[0].id;
  assert.deepEqual(result.links, [{ id: link, startIndex: 3, length: 8, label: 'Open issue' }]);
  h.send({ type: 'terminal', id, op: 'activateLink', link, session: 1 });
  h.send({ type: 'terminal', id, op: 'activateLink', link, session: 2 });
  assert.deepEqual(await h.message(), { source: 'Profile PTY', offset: 3 });
  h.command('fixture.removeProfileLinks');
  assert.deepEqual(await next(h, 'linkProvider'), { op: 'linkProvider', id, enabled: false });
  await h.stop();
});

test('Split locations resolve immediate pseudo and later process terminal parents, independent input and close', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('fixture.splitPty');
  const left = await next(h, 'open');
  const right = await next(h, 'open');
  assert.equal(left.parentId, undefined);
  assert.equal(right.parentId, left.id);
  assert.notEqual(right.id, left.id);
  assert.equal((await next(h, 'show')).id, right.id);
  assert.deepEqual(await h.message(), { opened: 'Left' });
  assert.deepEqual(await h.message(), { opened: 'Right' });
  const output = new Map();
  for (const pane of [right, left]) {
    h.send({ type: 'terminal', op: 'select', id: pane.id });
    assert.deepEqual(await h.message(), { active: pane.name });
    h.send({ type: 'terminal', op: 'input', id: pane.id, text: pane.name });
    while (!output.get(pane.id)?.includes('input ' + pane.name)) {
      const { id, text } = await next(h, 'data');
      output.set(id, (output.get(id) ?? '') + text);
    }
  }
  h.command('fixture.splitShell');
  const child = await next(h, 'open');
  assert.equal(child.parentId, right.id);
  assert.equal(child.custom, false);
  assert.equal((await next(h, 'show')).id, child.id);
  assert.deepEqual(await h.message(), { opened: 'Child' });
  h.send({ type: 'terminal', op: 'close', id: right.id });
  assert.equal((await next(h, 'close')).id, right.id);
  assert.deepEqual(await h.message(), { closed: 'Right' });
  h.send({ type: 'terminal', op: 'input', id: child.id, text: 'alive' });
  assert.equal((await next(h, 'input')).text, 'alive');
  await h.stop();
});

test('terminal Find commands target only the selected extension terminal', async t => {
  const h = await launch(t, project(t), fixture);
  h.command('fixture.pty');
  const { id } = await next(h, 'open');
  await next(h, 'show');
  while (!(await next(h, 'data')).text.includes('input echo')) {}
  h.send({ type: 'terminal', op: 'select', id });
  for (const op of ['focusFind', 'findPrevious', 'findNext', 'toggleFindRegex',
    'toggleFindWholeWord', 'toggleFindCaseSensitive', 'hideFind']) {
    const command = 'workbench.action.terminal.' + op;
    h.command(command);
    assert.deepEqual(await next(h, 'find'), { id, op: 'find', command });
  }
  h.send({ type: 'terminal', op: 'select', id: null });
  h.command('workbench.action.terminal.focusFind');
  h.command('fixture.dispose');
  assert.equal((await next(h, 'close')).id, id);
  await h.stop();
});

test('PTY title changes reach both the terminal pane and the extension, and hide keeps the PTY alive', async t => {
  const h = await launch(t, project(t), profileFixture);
  start(h, 'fixture.virtual');
  const { id } = await next(h, 'open');
  await next(h, 'show');
  await next(h, 'data');
  h.send({ type: 'terminal', id, op: 'select' });
  h.send({ type: 'terminal', id, op: 'input', text: 'rename' });
  assert.deepEqual(await next(h, 'title'), { op: 'title', id, name: 'Renamed PTY' });
  h.command('fixture.hideProfile');
  assert.equal((await next(h, 'hide')).id, id);
  assert.equal(await h.message(), 'Renamed PTY');
  h.send({ type: 'terminal', id, op: 'input', text: 'alive' });
  assert.match((await next(h, 'data')).text, /key alive/);
  await h.stop();
});

test('terminal profile disposal leaves other profiles available, and the window learns about it', async t => {
  const h = await launch(t, project(t), profileFixture);
  const labels = async () => (await h.next('terminalProfiles')).profiles.map(profile => profile.label);
  assert.deepEqual(await labels(), ['Virtual Profile', 'Process Profile']);
  start(h, 'fixture.virtual');
  const first = await next(h, 'open');
  await next(h, 'show');
  await next(h, 'data');

  h.command('fixture.toggleProfile');
  assert.equal(await h.message(), false);
  assert.deepEqual(await labels(), ['Process Profile']);
  start(h, 'fixture.virtual');
  assert.match((await h.next('error')).text, /No terminal profile provider registered for id "fixture.virtual"/);
  h.command('fixture.toggleProfile');
  assert.equal(await h.message(), true);
  assert.deepEqual(await labels(), ['Virtual Profile', 'Process Profile']);
  start(h, 'fixture.process');
  const second = await next(h, 'open');
  assert.equal(second.name, 'Profile process');
  assert.notEqual(first.id, second.id);
  await h.stop(/Error: No terminal profile provider registered/);
});
