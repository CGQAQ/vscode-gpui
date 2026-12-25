import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { fileUri, launch, project } from './helpers.mjs';

const fixture = resolve('test/row-menus-fixture');
const titles = items => items.map(({ title, group, enabled }) => [title, group, enabled & 1]);

/** The menus of each place as the window knows them, and the next event that fits. */
function follow(h) {
  const places = {};
  const next = async (...types) => {
    for (;;) {
      const event = await h.next('rowMenus', ...types);
      if (event.type !== 'rowMenus') return event;
      places[event.place] = event.menus;
    }
  };
  return {
    places, next,
    /** Waits until the menus of a place are as they should be. */
    async shows(place, fits) {
      while (!fits(places[place] ?? [])) {
        const event = await h.next('rowMenus');
        places[event.place] = event.menus;
      }
    },
    async until(type, fits) {
      for (;;) {
        const event = await next(type);
        if (fits(event)) return event;
      }
    },
    run: (place, target, command = 'rows.tell') => h.send({ type: 'rowCommand', place, command, target }),
    menu: (place, number) => titles(places[place][number] ?? []),
  };
}

test('extensions have menus in the call stack, in Variables, in Watch and in the toolbar', async t => {
  const p = project(t);
  const counter = resolve('../examples/counter-debug');
  mkdirSync(join(p.root, '.vscode'));
  copyFileSync(join(counter, '.vscode/launch.json'), join(p.root, '.vscode/launch.json'));
  const file = join(p.root, 'demo.counter');
  copyFileSync(join(counter, 'demo.counter'), file);
  const h = await launch(t, p, counter, fixture);
  const { until, shows, run, menu, places } = follow(h);
  const debug = async (kind, fits = () => true) => (await until('debug', e => e.update.kind === kind && fits(e.update))).update;
  h.send({ type: 'debug', action: 'start', file });
  h.result(await h.next('pick'), 0);
  const { rows, session } = await debug('threads', u => u.rows.some(row => row.paused));
  const { frames, context } = await debug('stack');
  const { items: [count] } = await debug('variables', u => u.parent === 1);
  const place = 'debug/callstack/context', thread = `thread:${session}:1`;
  assert.deepEqual(menu('debug/toolBar', 0), [['Tell', 'navigation', 1]]);
  run('debug/toolBar');
  assert.deepEqual(await h.message(), []);

  assert.deepEqual(menu(place, frames[0].menu), [['Tell', 'inline', 1]]);
  run(place, { session, frame: frames[0].id });
  const [uri, frame] = await h.message();
  assert.equal(uri, fileUri(file));
  assert.deepEqual([frame.sessionId, frame.threadId, frame.frameName], [session, thread, frames[0].name]);
  assert.equal(frame.frameId, `stackframe:${thread}:0:demo.counter`);
  assert.deepEqual(frame.frameLocation.source, { path: 'file:demo.counter' });
  assert.equal(frame.frameLocation.range.startLineNumber, frames[0].line);
  assert.deepEqual(menu(place, rows[0].menu), [['Tell', '', 1]]);
  run(place, { session, thread: 1 });
  assert.deepEqual(await h.message(), [1, { sessionId: session, threadId: thread }]);
  await shows(place, menus => menus.some(items => titles(items).join() === 'Other,,0,Tell,,1'));
  // A command that is off does nothing, also if a menu still shows it as on.
  run(place, { session }, 'rows.other');
  run(place, { session: 'gone' });
  run(place, { session });
  assert.deepEqual(await h.message(), [session, { sessionId: session }]);

  assert.deepEqual(menu('debug/variables/context', count.menu), [['Tell', '', 1]]);
  run('debug/variables/context', { context: 'old', parent: 1, index: 0 });
  run('debug/variables/context', { context, parent: 1, index: 0 });
  assert.deepEqual(await h.message(), [{ sessionId: session, container: { name: 'Locals', variablesReference: 1, expensive: false },
    variable: { name: 'count', evaluateName: 'count', value: '0', type: 'number', variablesReference: 0 } }]);
  h.send({ type: 'debug', action: 'variables', context, id: 2 });
  const { items: [line] } = await debug('variables', u => u.parent === 2);
  run('debug/variables/context', { context, parent: 2, index: 0 });
  const [{ container: program }] = await h.message();
  assert.deepEqual([line.name, program.name, program.variablesReference, program.evaluateName], ['line', 'program', 2, 'program']);
  h.send({ type: 'debug', action: 'watch', context, expression: 'count' });
  const { item } = await debug('watch');
  assert.deepEqual(menu('debug/watch/context', item.watchMenu), [['Tell', '', 1]]);
  assert.deepEqual(menu('debug/watch/context', count.watchMenu), []);
  run('debug/watch/context', { context, expression: 'count' });
  const [{ container, variable }] = await h.message();
  assert.equal(container, undefined);
  assert.deepEqual([variable.name, variable.value, variable.evaluateName], ['count', '0', 'count']);

  // Before the menu of a value opens, the debugger says how it can watch the value.
  const asks = async (place, target) => {
    h.send({ type: 'rowMenu', id: 1, place, target });
    const { says, items } = await until('rowMenu', () => true);
    return [says, items.map(item => item.title)];
  };
  const all = { breakWhenValueIsReadSupported: true, breakWhenValueChangesSupported: true, breakWhenValueIsAccessedSupported: true };
  const none = { breakWhenValueIsReadSupported: false, breakWhenValueChangesSupported: false, breakWhenValueIsAccessedSupported: false };
  assert.deepEqual(await asks('debug/variables/context', { context, parent: 1, index: 0 }), [all, ['Tell']]);
  assert.deepEqual(await asks('debug/watch/context', { context, expression: 'count' }), [all, ['Tell']]);
  assert.deepEqual((await asks('debug/variables/context', { context, parent: 2, index: 0 }))[0], none);
  assert.deepEqual(await asks('debug/variables/context', { context: 'old', parent: 1, index: 0 }), [undefined, []]);

  h.command('rows.on');
  const on = () => places[place].some(items => titles(items).join() === 'Other,,1,Tell,,1');
  while (!on()) places[place] = (await h.next('rowMenus')).menus;
  await h.stop();
});

test('extensions have menus for tests, their results and their messages', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const { until, shows, run, menu } = follow(h);
  const testing = (op, id) => h.send({ type: 'testing', op, id });
  const tree = fits => until('testing', ({ snapshot }) => fits(snapshot.items));
  testing('open');
  await tree(items => items.length > 0);
  testing('toggle', 'rows\0maths');
  const { snapshot: { items } } = await tree(items => items.some(item => item.label === 'adds'));
  const [maths, adds] = items;
  const place = 'testing/item/context';
  assert.deepEqual([menu(place, maths.menu), menu(place, adds.menu)], [[], [['Tell', 'inline', 1]]]);
  assert.deepEqual(menu('testing/profiles/context', 0), []);
  assert.deepEqual(menu('testing/profiles/context', 1), [['Tell', '', 1]]);
  run(place, { id: adds.id });
  assert.deepEqual(await h.message(), [{ test: 'adds', parent: 'maths' }]);
  run('testing/profiles/context', { group: 'debug' });
  assert.deepEqual(await h.message(), []);
  run(place, { id: 'rows' }, 'rows.other');
  run(place, { id: maths.id });
  run(place, { id: adds.id });
  assert.deepEqual(await h.message(), [{ test: 'adds', parent: 'maths' }]);

  testing('run');
  const { runs: [result] } = await until('testResults', ({ runs }) => runs[0]?.running === false);
  const failed = result.tests.find(test => test.label === 'adds');
  // The groups of VS Code have the sign of the order in their names.
  await shows(place, menus => menus.some(items => titles(items).join() === 'Tell,builtin@1,1,Tell,inline,1'));
  const list = 'testing/item/result';
  assert.deepEqual([result.menu, result.tasks[0].menu, failed.menu].map(number => menu(list, number).length), [1, 1, 1]);
  run(list, { run: result.id });
  assert.deepEqual(await h.message(), [result.id]);
  const task = { testRunName: 'Task', controllerId: 'rows', resultId: result.id };
  run(list, { run: result.id, task: 0 });
  const [found] = await h.message();
  assert.deepEqual({ ...found, taskId: undefined }, { ...task, taskId: undefined });
  run(list, { run: result.id, task: 0, test: failed.id });
  assert.deepEqual(await h.message(), [{ test: 'adds', parent: 'maths' }, found]);
  const [message, plain] = failed.messages;
  assert.deepEqual([message, plain].map(({ menu: number }) => menu('testing/message/context', number).length), [1, 0]);
  run('testing/message/context', { run: result.id, message: message.handle });
  assert.deepEqual(await h.message(), [{ test: { test: 'adds', parent: 'maths' }, message: { message: 'Does not match' } }, found]);
  assert.deepEqual([message, plain].map(({ content }) => menu('testing/message/content', content).length), [1, 0]);
  run('testing/message/content', { run: result.id, message: plain.handle });
  run('testing/message/content', { run: result.id, message: message.handle });
  assert.equal((await h.message()).length, 1);
  await h.stop();
});

test('extensions have a menu for conversations in the Comments view', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const { until, run, menu } = follow(h);
  const { threads } = await until('reviewComments', event => event.threads.length === 2 && event.threads[1].canReply === false);
  const place = 'commentsView/commentThread/context';
  assert.deepEqual(threads.map(thread => menu(place, thread.menu)), [[['Tell', 'inline', 1]], []]);
  // The conversation in the editor has menus of its own.
  assert.deepEqual(threads.map(thread => thread.actions), [[], []]);
  const target = ({ controller, handle }) => ({ controller, handle });
  run(place, target(threads[1]));
  run(place, { controller: 99, handle: 0 });
  run(place, target(threads[0]));
  assert.deepEqual(await h.message(), [{ talk: 'Open' }]);
  await h.stop();
});

test('extensions have menus in the rows of Git', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const { shows, run, menu } = follow(h);
  await shows('scm/resourceState/context', menus => menus[1]?.length);
  await shows('scm/resourceFolder/context', menus => menus[0]?.length);
  assert.deepEqual([0, 1].map(group => menu('scm/resourceState/context', group)), [[], [['Tell', '', 1]]]);
  const file = (name, status) => ({ path: join(p.root, name), status });
  run('scm/resourceState/context', { group: 0, files: [file('a.js', 'M')] });
  run('scm/resourceState/context', { group: 1, files: [file('a.js', 'U')] });
  assert.deepEqual(await h.message(), [{ resource: 'file:a.js' }]);
  assert.deepEqual(menu('scm/resourceFolder/context', 0), [['Tell', 'inline', 1]]);
  run('scm/resourceFolder/context', { group: 0, files: [file('a.js', 'M'), file('b.js', 'R')] });
  assert.deepEqual(await h.message(), [{ resource: 'file:a.js' }, { resource: 'file:b.js' }]);
  run('scm/title', { root: p.root });
  assert.deepEqual(await h.message(), [{ id: 'git', label: 'Git', rootUri: 'file:project' }]);
  await h.stop();
});

test('extensions have menus for repositories, for folders of changes and above a change', async t => {
  const p = project(t);
  const h = await launch(t, p, fixture);
  const { until, run, menu } = follow(h);
  const { handle, provider } = await until('scm', event => event.provider?.groups[0]?.resources.length === 3);
  const [group] = provider.groups;
  const shown = number => titles(provider.actions[number]);
  assert.deepEqual([shown(0), shown(1), shown(2)], [[], [['Tell', '', 1]], [['Tell', 'inline', 1]]]);
  assert.deepEqual(shown(group.folders), [['Tell', 'inline', 1]]);
  const command = target => h.send({ type: 'scm', op: 'menu', handle, command: 'rows.tell', ...target });
  command({});
  assert.deepEqual(await h.message(), [{ provider: 'rows' }]);
  command({ group: group.handle, resources: [99] });
  command({ group: group.handle, resources: group.resources.slice(1).map(resource => resource.handle) });
  assert.deepEqual(await h.message(), [{ resource: 'file:b.js' }, { resource: 'file:c.js' }]);

  h.send({ type: 'document', path: p.path, version: 1, languageId: 'javascript', text: 'after\n', dirty: false, active: true,
    anchor: { line: 0, character: 0 }, activePosition: { line: 0, character: 0 } });
  h.send({ type: 'scmGutter', path: p.path, session: 1, version: 1 });
  const { ranges, resource, menu: number } = await until('scmGutter', event => event.ranges?.length);
  const place = 'scm/change/title';
  assert.deepEqual([menu(place, 0), menu(place, number)], [[], [['Tell', '', 1]]]);
  run(place, { path: p.path, resource, ranges, index: 0 });
  const [uri, changes, index] = await h.message();
  assert.deepEqual([uri, changes.length, index], ['file:test.js', 1, 0]);
  assert.deepEqual([changes[0].modifiedStartLineNumber, changes[0].modifiedEndLineNumber], [1, 1]);
  await h.stop();
});
