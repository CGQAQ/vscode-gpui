// Menus of extensions for tests, for their results and for the messages of
// failed ones. The shapes of the arguments are those of Code - OSS.
import { MarshalledId } from 'vs/base/common/marshallingIds.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { InternalTestItem, TestControllerCapability as Can, TestItemExpandState as Expand, TestRunProfileBitset as Group,
  testResultStateToContextValues as names } from 'vs/workbench/contrib/testing/common/testTypes.js';

const peek = 'editor.contrib.testingOutputPeek';
const groups = new Map([['run', Group.Run], ['debug', Group.Debug], ['coverage', Group.Coverage]]);

export function testMenus({ places, controllers, nodes, tree, watch, hides }) {
  const results = new Map();

  function itemKeys(id, item) {
    let can = 0;
    for (const { tag, group } of controllers.get(TestId.root(id))?.profiles.values() ?? []) {
      if (!tag || item.tags?.includes(tag)) can |= group;
    }
    return {
      testId: TestId.localId(id), controllerId: TestId.root(id), 'testing.testItemHasUri': !!item.uri,
      'testing.hasRunnableTests': !!(can & Group.Run), 'testing.hasDebuggableTests': !!(can & Group.Debug),
      'testing.hasCoverableTests': !!(can & Group.Coverage),
    };
  }

  function rowKeys(id, item, state, outdated) {
    const mode = watch(id);
    return { ...itemKeys(id, item), view: 'workbench.view.testing', 'testing.testItemIsHidden': hides(id),
      'testing.canRefresh': TestId.isRoot(id) && !!(controllers.get(id)?.capabilities & Can.Refresh),
      'testing.isContinuousModeOn': mode === 'active', 'testing.isParentRunningContinuously': mode === 'inherited',
      'testing.supportsContinuousRun': !!mode, testResultOutdated: outdated, testResultState: state };
  }

  /** A test with the groups around it. A controller is not a test. */
  function chain(id, nodes = tree().nodes) {
    if (TestId.isRoot(id)) return { controller: id };
    const tests = [];
    for (const step of TestId.fromString(id).idsFromRoot()) {
      const node = !step.isRoot && nodes.get(step.toString());
      if (node) tests.push({ expand: node.expand ?? Expand.NotExpandable, item: node.item });
    }
    return { $mid: MarshalledId.TestItemContext, tests };
  }

  const items = places.add('testing/item/context', ({ id }) => {
    const { nodes, states, results } = tree();
    const node = nodes.get(id);
    return node && { values: rowKeys(id, node.item, names[states.get(id) ?? 0], !!results.get(id)?.retired), args: [chain(id)] };
  });
  const gutter = places.add('testing/item/gutter', ({ id }) => {
    const node = nodes.get(id);
    return node && { values: itemKeys(id, node.item), args: [chain(id, nodes)] };
  });
  const profiles = places.add('testing/profiles/context', ({ group }) =>
    groups.has(group) ? { values: { 'testing.profile.context.group': group }, args: [] } : undefined);
  profiles.fix([...groups.keys()].map(group => ({ 'testing.profile.context.group': group })));

  // A finished run leaves nothing behind but this.
  const taskArgument = (run, { name, ctrlId, id }) => ({ testRunName: name, controllerId: ctrlId, resultId: run, taskId: id });
  const resultKeys = type => ({ peek, peekItemType: type });
  const testKeys = (type, { keys, state, outdated }) => ({ ...resultKeys(type), ...keys, testResultOutdated: outdated, testResultState: state });
  const messageKeys = (test, { contextValue }) => ({ ...testKeys('message', test), testMessage: contextValue });
  const contentKeys = ({ contextValue }) => ({ testResultOutdated: false, testMessage: contextValue || '' });
  const rows = places.add('testing/item/result', ({ run: id, task, test }) => {
    const run = results.get(id);
    if (!run) return;
    if (task == null) return { values: resultKeys('result'), args: [id] };
    const argument = run.tasks[task];
    if (!argument) return;
    if (test == null) return { values: resultKeys('task'), args: [argument] };
    const found = run.tests.get(test);
    return found && { values: testKeys('test', found), args: [{ $mid: MarshalledId.TestItemContext, tests: [found.test] }, argument] };
  });
  const message = isContent => ({ run: id, message: number }) => {
    const run = results.get(id), found = run?.messages[number], test = run?.tests.get(found?.testId);
    if (!test) return;
    const argument = { $mid: MarshalledId.TestMessageMenuArgs, test: test.test, message: found.message };
    return isContent ? { values: contentKeys(found.message), args: [argument] }
      : { values: messageKeys(test, found.message), args: [argument, run.tasks.find(task => task.taskId === found.task)] };
  };
  const messages = places.add('testing/message/context', message(false));
  const contents = places.add('testing/message/content', message(true));
  const usesResults = rows.used || messages.used || contents.used;

  return {
    begin: items.begin,
    item: (id, item, state, outdated) => items.number(items.used ? rowKeys(id, item, state, outdated) : {}),
    flush() { for (const place of [items, profiles, rows, messages, contents]) place.flush(); },
    /** The same for the icons of tests beside the line numbers. */
    gutter: { begin: gutter.begin, flush: gutter.flush, number: (id, item) => gutter.number(gutter.used ? itemKeys(id, item) : {}) },
    keepsMessages: messages.used || contents.used,
    /** Give the rows of a run their menus. */
    run(id, result, patch) {
      if (!usesResults) return patch;
      if (!results.has(id)) results.set(id, { tests: new Map(), messages: [] });
      const run = results.get(id);
      run.tasks = result.tasks.map(task => taskArgument(id, task));
      patch.menu = rows.number(resultKeys('result'));
      for (const task of patch.tasks) task.menu = rows.number(resultKeys('task'));
      for (const row of patch.tests) {
        const entry = result.getStateById(row.id);
        const test = { keys: itemKeys(row.id, entry.item), state: names[entry.ownComputedState], outdated: !!entry.retired, test: InternalTestItem.serialize(entry) };
        run.tests.set(row.id, test);
        row.menu = rows.number(testKeys('test', test));
        for (const sent of row.messages) {
          const { source: message, task } = sent;
          if (!message) continue;
          delete sent.source;
          sent.handle = run.messages.push({ message, task: run.tasks[task].taskId, testId: row.id }) - 1;
          sent.menu = messages.number(messageKeys(test, message));
          sent.content = contents.number(contentKeys(message));
        }
      }
      return patch;
    },
    forget(ids) { for (const id of ids) results.delete(id); },
  };
}
