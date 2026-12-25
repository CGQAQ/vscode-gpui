import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { project, launch } from './helpers.mjs';

async function fixture(t) {
  const p = project(t);
  const h = await launch(t, p, resolve('test/test-marks-fixture'));
  let version = 0;
  const edit = text => h.send({ type: 'document', path: p.path, version: ++version,
    languageId: 'javascript', text, active: true, dirty: false });
  const until = async matches => {
    for (;;) {
      const event = await h.next('testMarks');
      assert.equal(event.file, p.path);
      if (matches(event.marks, event.version)) return event;
    }
  };
  const states = marks => marks.map(({ tests }) => tests.map(({ state }) => state));
  const pick = (list, wanted) => {
    const { handle } = list.items.find(({ label }) => label === wanted);
    for (const [action, value] of [['selection', [handle]], ['accept']]) {
      h.send({ type: 'quickInput', ...list.options.live, action, value });
    }
  };
  edit('math\n  adds\n\n  case\n');
  return { p, h, edit, until, states, pick };
}

test('an open file gets its tests with their lines, names and profiles', async t => {
  const { p, h, until } = await fixture(t);
  const { marks } = await until(marks => marks.length === 3);
  assert.deepEqual(marks.map(({ line, column }) => [line, column]), [[0, 0], [1, 2], [3, 2]]);
  const [[math], [adds], cases] = marks.map(({ tests }) => tests);
  assert.deepEqual([math.label.trim(), math.group, math.state, math.other], ['Math', true, 'unset', false]);
  assert.deepEqual([adds.id, adds.group, adds.run, adds.debug, adds.coverage], ['marks\0math\0adds', false, true, true, false]);
  assert.deepEqual(cases.map(({ name, rank, other }) => [name, rank, other]),
    [['Small > case', 1, false], ['Big > case', 0, true]]);
  // Only one of the tests has an entry of the extension.
  assert.equal(adds.menu !== math.menu, true);
  let menus;
  do menus = await h.next('rowMenus'); while (menus.place !== 'testing/item/gutter' || !menus.menus[adds.menu]);
  assert.deepEqual(menus.menus[adds.menu].map(({ id }) => id), ['marks.path']);
  assert.deepEqual(menus.menus[math.menu], []);
  h.send({ type: 'rowCommand', place: 'testing/item/gutter', command: 'marks.path', target: { id: adds.id } });
  assert.equal((await h.next('message')).text.trim(), '$(beaker) Math > adds');

  // A closed file has none.
  h.send({ type: 'close', path: p.path });
  await until(marks => !marks.length);
  await h.stop();
});

test('marks show the latest results until these are cleared', async t => {
  const { h, until, states } = await fixture(t);
  const { marks } = await until(marks => marks.length === 3);
  const ids = marks.flatMap(({ tests }) => tests.map(({ id }) => id));
  const run = (group, list) => h.send({ type: 'testing', op: 'runTests', args: [group, list] });
  run('run', [ids[1]]);
  await until(marks => marks[1].tests[0].state === 'passed');
  run('run', ids.slice(2));
  const failed = await until(marks => marks[2].tests[1].state === 'passed');
  assert.deepEqual(states(failed.marks), [['failed'], ['passed'], ['failed', 'passed']]);
  assert.deepEqual(failed.marks[2].tests.map(({ says }) => says), [true, false]);
  run('debug', [ids[0]]);
  await until(marks => marks[0].tests[0].state === 'passed');
  h.command('marks.retire');
  await until(marks => marks[1].tests[0].retired && !marks[2].tests[0].retired);
  h.send({ type: 'testing', op: 'clear' });
  const { marks: cleared } = await until(marks => marks[0].tests[0].state === 'unset');
  assert.deepEqual(states(cleared), [['unset'], ['unset'], ['unset', 'unset']]);
  await h.stop();
});

test('a test that an extension moves says for which version of the text', async t => {
  const { h, edit, until } = await fixture(t);
  await until(marks => marks.length === 3);
  edit('math\n\n  adds\n\n  case\n');
  h.command('marks.move');
  const { version, marks } = await until(marks => marks[1].line === 2);
  assert.deepEqual([version, marks[1].tests.length], [2, 1]);
  await h.stop();
});

test('a profile for a test, and a test of a long list, can be chosen', async t => {
  const { h, until, pick } = await fixture(t);
  const { marks } = await until(marks => marks.length === 3);
  const [small, big] = marks[2].tests;
  h.send({ type: 'testing', op: 'runUsing', id: big.id });
  const profiles = await h.next('pick');
  assert.deepEqual(profiles.items.map(({ label }) => label).sort(), ['Debug', 'Run', 'Slow']);
  pick(profiles, 'Slow');
  await until(marks => marks[2].tests[1].state === 'passed');
  h.send({ type: 'testing', op: 'moreTests', args: [small.id, big.id] });
  const tests = await h.next('pick');
  assert.deepEqual(tests.items.map(({ label }) => label), ['Big > case', 'Small > case']);
  pick(tests, 'Small > case');
  const actions = await h.next('pick');
  assert.deepEqual(actions.items.map(({ label }) => label), ['Run Test', 'Debug Test', 'Reveal in Test Explorer']);
  pick(actions, 'Run Test');
  await until(marks => marks[2].tests[0].state === 'failed');
  await h.stop();
});
