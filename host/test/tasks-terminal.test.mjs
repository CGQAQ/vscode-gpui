import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { ended, waiting } from '../src/tasks/states.mjs';
import { launch, project } from './helpers.mjs';

async function terminal(h, op) {
  let event;
  do { event = (await h.next('terminal')).event; } while (event.op === 'status' && op !== 'status');
  assert.equal(event.op, op);
  return event;
}

async function task(h, op) {
  const { event } = await h.next('task');
  assert.equal(event.op, op);
  return event;
}

function profile(t) {
  return { ...project(t), env: { CODE_GPUI_TASK_TERMINALS: '1' } };
}

async function choose(h, row = 0) {
  h.send({ type: 'task', op: 'pick' });
  await h.take(row);
  const confirm = await h.next('taskConfirm');
  h.result(confirm, true);
  return confirm;
}

async function approve(h, row = 0) {
  const confirm = await choose(h, row);
  await task(h, 'started');
  return confirm;
}

test('native task terminals launch the reviewed argv, stream UTF-8 diagnostics, and replace only completed slots', async t => {
  const p = profile(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    presentation: { focus: true }, tasks: [
      { label: 'Compile', type: 'process', command: 'compiler', args: ['literal space', '$PATH'],
        problemMatcher: '$gcc', options: { env: { A: 'a', B: null } } },
      { label: 'Test', type: 'shell', command: 'test', presentation: { reveal: 'silent' } },
      { label: 'Hidden', type: 'process', command: 'missing', presentation: { reveal: 'never', close: true } },
    ],
  }));
  const h = await launch(t, p);
  const review = await approve(h, 'Compile');
  const open = await terminal(h, 'open');
  assert.deepEqual([open.shell, ...open.args], review.command);
  assert.equal(open.task, true);
  assert.deepEqual(open.env, { A: 'a', B: null });
  assert.equal((await terminal(h, 'show')).preserveFocus, false);
  const send = (id, op, data = {}) => h.send({ type: 'terminal', id, op, ...data });
  send(open.id, 'pid', { pid: 12345 });
  const text = Buffer.from('test.js:1:1: warning: 🌕\r\n');
  for (const chunk of [text.subarray(0, -4), text.subarray(-4)]) {
    send(open.id, 'shellOutput', { data: chunk.toString('base64') });
  }
  send(open.id, 'exit', { code: 0 });
  assert.equal((await terminal(h, 'data')).text, '\x1b[0m\x1b[7m * \x1b[0m Terminal will be reused by tasks, press any key to close it. \x1b[0m\n\r');
  assert.match((await terminal(h, 'title')).name, /Completed/);
  assert.match((await task(h, 'output')).text, /warning: 🌕/);
  assert.equal((await task(h, 'ended')).code, 0);
  assert.equal((await h.next('diagnostics')).items[0].message, '🌕');
  const second = await approve(h, 'Test');
  const shell = await terminal(h, 'open');
  assert.equal(shell.replaces, open.id);
  assert.equal(shell.message, '\x1b[0m\x1b[7m * \x1b[0m Executing task: ' + second.command.at(-1) + ' \x1b[0m\n\r\r\n');
  assert.equal((await terminal(h, 'close')).id, open.id);
  // The focus of all tasks counts more than what the task says.
  assert.equal((await terminal(h, 'show')).id, shell.id);
  assert.deepEqual([shell.shell, ...shell.args], second.command);
  assert.notEqual(shell.id, open.id);
  send(open.id, 'exit', { code: 1 });
  send(shell.id, 'pid', { pid: 12346 });
  send(shell.id, 'exit', { code: 5 });
  const told = (await terminal(h, 'data')).text;
  assert.match(told, /^\r\n.* \* .*The terminal process ".*" terminated with exit code: 5\./);
  assert.match(told, /Terminal will be reused/);
  assert.match((await terminal(h, 'title')).name, /code 5/);
  assert.equal((await terminal(h, 'show')).id, shell.id);
  assert.equal((await task(h, 'ended')).code, 5);
  await approve(h, 'Hidden');
  const hidden = await terminal(h, 'open');
  assert.equal(hidden.replaces, shell.id);
  assert.equal((await terminal(h, 'close')).id, shell.id);
  assert.equal((await terminal(h, 'show')).id, hidden.id);
  send(hidden.id, 'exit', { code: 1, error: 'launch failed' });
  assert.equal((await terminal(h, 'close')).id, hidden.id);
  assert.equal((await task(h, 'ended')).error, 'launch failed');
  await h.stop();
});

test('a terminal looks as its task says, and a key closes it after the end', async t => {
  const p = profile(t);
  mkdirSync(join(p.root, '.vscode'));
  const quiet = { reveal: 'never', echo: false, showReuseMessage: false, preserveTerminalName: true };
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ tasks: [
    { label: 'Own', type: 'process', command: 'own', icon: { id: 'rocket', color: 'terminal.ansiGreen' }, presentation: { ...quiet, panel: 'dedicated' } },
    { label: 'New', type: 'process', command: 'new', presentation: { reveal: 'never', panel: 'new' } },
    { label: 'Left', type: 'shell', command: 'left', group: 'test', presentation: { ...quiet, group: 'pair' } },
    { label: 'Right', type: 'shell', command: 'right', presentation: { ...quiet, group: 'pair', clear: true } },
    { label: 'Loud', type: 'process', command: 'loud', problemMatcher: '$gcc', presentation: { ...quiet, reveal: 'silent', revealProblems: 'onProblem' } },
    { label: 'Silent', type: 'process', command: 'silent', problemMatcher: '$gcc', presentation: { ...quiet, reveal: 'silent' } },
  ] }));
  const h = await launch(t, p);
  const exit = (id, code = 0) => h.send({ type: 'terminal', id, op: 'exit', code });
  const ended = async () => { let end; do { end = (await h.next('task')).event; } while (end.op !== 'ended'); };
  async function run(label, code) {
    await approve(h, label);
    const open = await terminal(h, 'open');
    if (open.replaces) assert.equal((await terminal(h, 'close')).id, open.replaces);
    if (code !== undefined) {
      exit(open.id, code);
      assert.equal((await terminal(h, 'data')).id, open.id);
    }
    return open;
  }
  const own = await run('Own', 0);
  assert.equal(own.message, undefined);
  assert.deepEqual([own.icon, own.color], ['rocket', 'terminal.ansiGreen']);
  await ended();
  // Another task doesn't use it, but the same one does.
  const fresh = await run('New', 0);
  assert.equal(fresh.replaces, undefined);
  await terminal(h, 'title');
  await ended();
  const again = await run('Own', 0);
  assert.equal(again.replaces, own.id);
  await ended();
  assert.equal((await run('New', 0)).replaces, undefined);
  await terminal(h, 'title');
  await ended();
  // Two of a group are side by side, and each uses the place of the one before.
  const left = await run('Left');
  assert.equal(left.icon, 'beaker');
  assert.equal(left.parentId, undefined);
  const right = await run('Right');
  assert.equal(right.parentId, left.id);
  exit(right.id);
  await terminal(h, 'data');
  await ended();
  const next = await run('Right');
  assert.deepEqual([next.replaces, next.clear, next.parentId], [right.id, true, undefined]);
  for (const { id } of [next, left]) {
    exit(id);
    await terminal(h, 'data');
    await ended();
    h.send({ type: 'terminal', id, op: 'input', text: 'x' });
    assert.equal((await terminal(h, 'close')).id, id);
  }
  // Problems bring up a view.
  const problem = Buffer.from('test.js:1:1: error: bad\r\n').toString('base64');
  const loud = await run('Loud');
  h.send({ type: 'terminal', id: loud.id, op: 'shellOutput', data: problem });
  exit(loud.id);
  await terminal(h, 'data');
  await h.next('diagnostics');
  const command = await h.next('nativeCommand');
  assert.equal(command.id, 'workbench.actions.view.problems');
  h.result(command);
  await ended();
  const silent = await run('Silent');
  h.send({ type: 'terminal', id: silent.id, op: 'shellOutput', data: problem });
  exit(silent.id);
  await terminal(h, 'data');
  assert.equal((await terminal(h, 'show')).id, silent.id);
  await h.stop();
});

test('a desktop restart cannot finish or open a new review until the native process exits', async t => {
  const p = profile(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({
    tasks: [{ label: 'Watch', type: 'process', command: 'watch' }],
  }));
  const h = await launch(t, p);
  await approve(h);
  const { id } = await terminal(h, 'open');
  await terminal(h, 'show');
  h.send({ type: 'task', op: 'restart' });
  assert.equal((await terminal(h, 'stopTask')).id, id);
  // The state queue remains responsive while the native process is stopping.
  h.send({ type: 'terminal', op: 'close', id });
  h.command('workbench.action.tasks.showTasks');
  await task(h, 'reveal');
  h.send({ type: 'terminal', id, op: 'exit', code: null });
  assert.equal((await terminal(h, 'close')).id, id);
  assert.equal((await task(h, 'ended')).cancelled, true);
  h.result(await h.next('taskConfirm'), false, false);
  await h.stop();
});

test('a CustomExecution gets the values of the variables in its definition', async t => {
  const h = await launch(t, profile(t), resolve('test/terminal-fixture'));
  h.command('fixture.named');
  h.result(await h.next('taskConfirm'), true);
  await task(h, 'started');
  await terminal(h, 'open');
  await terminal(h, 'show');
  const { text } = await terminal(h, 'data');
  assert.deepEqual(JSON.parse(text.split('\r\n')[0]), { type: 'sample-pty', text: 'project', more: ['${nobody}', 1] });
  await h.stop();
});

test('a CustomExecution gets the answers to the inputs in its definition', async t => {
  const p = profile(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode', 'tasks.json'), JSON.stringify({
    version: '2.0.0', inputs: [{ id: 'word', type: 'promptString', description: 'Word' }],
    tasks: [{ type: 'sample-pty', label: 'Asks', asks: ['${input:word}'] }],
  }));
  const h = await launch(t, p, resolve('test/terminal-fixture'));
  h.send({ type: 'task', op: 'pick' });
  const pick = await h.next('pick');
  h.result(pick, pick.items.find(item => item.label === 'Asks').handle);
  const question = await h.next('pick');
  assert.equal(question.title, 'Task input · Word');
  h.result(question, 'answer');
  h.result(await h.next('taskConfirm'), true);
  await task(h, 'started');
  await terminal(h, 'open');
  await terminal(h, 'show');
  const { text } = await terminal(h, 'data');
  assert.deepEqual(JSON.parse(text.split('\r\n')[0]), { type: 'sample-pty', asks: ['answer'] });
  await h.stop();
});

test('interactive CustomExecution receives input, reports dimensions and ends when its pane closes', async t => {
  const h = await launch(t, profile(t), resolve('test/terminal-fixture'));
  h.command('fixture.watch');
  h.result(await h.next('taskConfirm'), true);
  await task(h, 'started');
  const { id, custom } = await terminal(h, 'open');
  assert.equal(custom, true);
  await terminal(h, 'show');
  assert.match((await terminal(h, 'data')).text, /Watching/);
  h.send({ type: 'terminal', op: 'resize', id, columns: 91, rows: 32 });
  assert.match((await terminal(h, 'data')).text, /size 91x32/);
  h.send({ type: 'terminal', op: 'input', id, text: 'hello' });
  assert.match((await terminal(h, 'data')).text, /input hello/);
  h.send({ type: 'terminal', op: 'close', id });
  await terminal(h, 'close');
  let event;
  do { event = (await h.next('task')).event; } while (event.op === 'output');
  assert.equal(event.op, 'ended');
  assert.equal(event.cancelled, true);
  await h.stop();
});

test('a task says how it is doing', async t => {
  const p = profile(t);
  mkdirSync(join(p.root, '.vscode'));
  writeFileSync(join(p.root, '.vscode/tasks.json'), JSON.stringify({ tasks: [
    { label: 'Watch', type: 'process', command: 'tsc', isBackground: true, problemMatcher: '$tsc-watch' },
    { label: 'Serve', type: 'process', command: 'serve', isBackground: true, problemMatcher: [] },
    { label: 'Lint', type: 'process', command: 'lint', problemMatcher: '$gcc' },
  ] }));
  const h = await launch(t, p);
  // It is also shown, gets another title and goes away.
  const next = async op => {
    let event;
    do { event = (await h.next('terminal')).event; } while (event.op !== op);
    return event;
  };
  const state = async () => {
    const { state, waits } = await next('status');
    return [state, waits];
  };
  const print = (id, text) => h.send({ type: 'terminal', id, op: 'shellOutput', data: Buffer.from(text).toString('base64') });
  const exit = (id, code) => h.send({ type: 'terminal', id, op: 'exit', code });

  await choose(h, 'Watch');
  const watch = await next('open');
  assert.deepEqual(await state(), ['running', undefined]);
  print(watch.id, "a.ts(1,2): error TS1005: ';' expected.\nFound 1 error. Watching for file changes.\n");
  assert.deepEqual(await state(), ['errors', true]);
  print(watch.id, 'File change detected. Starting incremental compilation...\n');
  assert.deepEqual(await state(), ['running', undefined]);
  print(watch.id, 'Found 0 errors. Watching for file changes.\n');
  assert.deepEqual(await state(), ['succeeded', true]);
  exit(watch.id, 0);
  assert.deepEqual(await state(), [undefined, undefined], 'it is over, and nothing was wrong');

  // Nothing would ever say that this one is done.
  await choose(h, 'Serve');
  const serve = await next('open');
  exit(serve.id, 3);
  assert.deepEqual(await state(), ['errors', undefined]);

  await choose(h, 'Lint');
  const lint = await next('open');
  assert.deepEqual(await state(), ['running', undefined]);
  print(lint.id, 'a.c:1:1: warning: careful\n');
  exit(lint.id, 0);
  assert.deepEqual(await state(), ['warnings', undefined]);
  await h.stop();
});

test('the worst problem decides about a task', () => {
  assert.deepEqual(ended(0, 0, false), { state: 'succeeded' });
  assert.deepEqual(ended(0, 2, false), { state: 'succeeded' });
  assert.deepEqual(ended(0, 0, true), {});
  assert.deepEqual(ended(0, 4, true), { state: 'warnings' });
  assert.deepEqual(ended(0, 8, false), { state: 'errors' });
  assert.deepEqual(ended(1, 0, false), { state: 'errors' });
  assert.deepEqual(ended(undefined, 0, false), {});
  assert.deepEqual(waiting({ found: 0, worst: 0 }), { state: 'succeeded', waits: true });
  assert.deepEqual(waiting({ found: 2, worst: 2 }), { state: 'infos', waits: true });
  assert.deepEqual(waiting({ found: 1, worst: 1 }), {});
});
