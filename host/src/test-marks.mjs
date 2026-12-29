// The tests of the open files and how they ended last, for the icons beside
// the line numbers. What belongs to a line, and what its menu has, follows
// `testingDecorations.ts` of Code - OSS.
import { stripIcons } from 'vs/base/common/iconLabels.js';
import { URI } from 'vs/base/common/uri.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { isFailedState } from 'vs/workbench/contrib/testing/common/testingStates.js';
import { simplifyTestsToExecute } from 'vs/workbench/contrib/testing/common/testService.js';
import { TestItemExpandState as Expand, TestResultState as State, TestRunProfileBitset as Group,
  testResultStateToContextValues as names } from 'vs/workbench/contrib/testing/common/testTypes.js';
import { testsIn } from './test-commands.mjs';
import { keyOf, resourceOf } from './texts.mjs';
import { say } from './words.mjs';

const mostResults = 128;
const groups = [['run', Group.Run], ['debug', Group.Debug], ['coverage', Group.Coverage]];
const byName = (a, b) => (a.sortText || a.label).localeCompare(b.sortText || b.label);

/** Names that tell the tests of a line apart, with as many of their groups in front as that takes. */
export function ownNames(tests, labelOf) {
  const rows = tests.map(({ extId, label }) => ({ name: label, parent: TestId.fromString(extId).parentId }));
  for (;;) {
    const count = new Map();
    for (const { name } of rows) count.set(name, (count.get(name) ?? 0) + 1);
    const alike = rows.filter(row => count.get(row.name) > 1 && row.parent);
    if (!alike.length) return rows.map(({ name }) => stripIcons(name).split('\n', 1)[0]);
    for (const row of alike) {
      row.name = labelOf(row.parent.toString()) + ' > ' + row.name;
      row.parent = row.parent.parentId;
    }
  }
}

export function testMarks({ api, nodes, controllers, menu, open, send, dispatch, choose, execute, action }) {
  let results = [];
  let files = new Set();
  let timer;
  const sent = new Map();
  const synced = new Map();
  const keys = new WeakMap();
  const unfolded = new WeakSet();

  /** The result that a test has by now, from the latest run that says something about it. */
  function latest(id) {
    for (const result of results) {
      const found = result.getStateById(id);
      if (found && found.computedState !== State.Unset) return found;
    }
  }

  function keyFor(item) {
    if (!keys.has(item)) keys.set(item, item.uri && keyOf(URI.revive(item.uri)));
    return keys.get(item);
  }

  function abilities({ extId, tags }) {
    const can = [];
    let other = false;
    for (const { group, tag } of controllers.get(TestId.root(extId))?.profiles.values() ?? []) {
      if (tag && !TestId.isRoot(extId) && !tags?.includes(tag)) continue;
      other ||= can.includes(group);
      can.push(group);
    }
    return { ...Object.fromEntries(groups.map(([name, group]) => [name, can.includes(group)])), other };
  }

  function marksOf(items, parents) {
    const lines = new Map();
    for (const item of items) {
      const line = item.range.startLineNumber;
      if (!lines.has(line)) lines.set(line, []);
      lines.get(line).push(item);
    }
    return [...lines].sort(([a], [b]) => a - b).map(([line, tests]) => {
      const own = ownNames(tests, id => nodes.get(id)?.item.label), order = [...tests].sort(byName);
      return { line: line - 1, column: tests[0].range.startColumn - 1, tests: tests.map((item, index) => {
        const result = latest(item.extId);
        return { id: item.extId, label: stripIcons(item.label), name: own[index], rank: order.indexOf(item),
          group: parents.has(item.extId), ...abilities(item), menu: menu.number(item.extId, item),
          state: names[result?.computedState ?? State.Unset], retired: !!result?.retired,
          says: !!result?.tasks.some(task => task.messages.length) };
      }) };
    });
  }

  function publish() {
    timer = undefined;
    const found = new Map([...files].map(key => [key, []]));
    const parents = new Set();
    for (const [id, node] of nodes) {
      parents.add(TestId.parentId(id));
      const file = found.get(keyFor(node.item));
      if (!file) continue;
      if (node.item.range) file.push(node.item);
      // Tests that come after their file was opened are looked for as well.
      if (node.expand === Expand.Expandable && !unfolded.has(node)) {
        unfolded.add(node);
        dispatch(api.$expandTest(id, 0));
      }
    }
    menu.begin();
    const news = [];
    for (const [file, items] of found) {
      const marks = marksOf(items, parents), text = JSON.stringify([marks, synced.get(file)]);
      if (text === (sent.get(file) ?? '[[],null]')) continue;
      sent.set(file, text);
      news.push({ type: 'testMarks', file, version: synced.get(file), marks });
    }
    menu.flush();
    news.forEach(send);
  }

  function changed() { timer ??= setTimeout(publish, 100); }

  // Those that still run come first, and then those that began last.
  const newestFirst = () => results.sort((a, b) =>
    Number(b.completedAt === undefined) - Number(a.completedAt === undefined) || (b.insertOrder ?? -1) - (a.insertOrder ?? -1));

  return {
    changed, abilities, latest,
    isNewest: result => results[0] === result,
    /** Other files are open, or fewer. */
    sync() {
      const now = new Set(open()), added = [...now].filter(key => !files.has(key));
      if (!added.length && now.size === files.size) return;
      for (const key of files) {
        if (now.has(key)) continue;
        if (sent.delete(key)) send({ type: 'testMarks', file: key, marks: [] });
        synced.delete(key);
      }
      files = now;
      changed();
      if (controllers.size) for (const key of added) dispatch(testsIn(resourceOf(key), api, nodes));
    },
    /** An extension has looked for its tests in this version of a file. */
    synced(uri, version) {
      const key = uri && keyOf(URI.revive(uri));
      if (files.has(key) && version != null) synced.set(key, version);
    },
    began(result) {
      results.unshift(result);
      newestFirst();
      results.length = Math.min(results.length, mostResults);
    },
    finished: newestFirst,
    all: () => results,
    /** Results of an earlier window, the latest one first. */
    restore(list) { results.push(...list); },
    retire(ids) { for (const result of results) result.markRetired(ids); },
    clear() { results = results.filter(({ completedAt }) => completedAt === undefined); },
    /** The tests that a click runs: a group in place of all that it has. */
    chosen(ids) {
      const count = new Map();
      for (const id of nodes.keys()) count.set(TestId.parentId(id), (count.get(TestId.parentId(id)) ?? 0) + 1);
      const node = id => nodes.has(id) ? { item: nodes.get(id).item, children: { size: count.get(id) ?? 0 } } : undefined;
      return simplifyTestsToExecute({ getNodeById: node }, ids.map(node).filter(Boolean)).map(({ item }) => item);
    },
    /** For a line with more tests than a menu should have. */
    async pick(ids) {
      const tests = ids.map(id => nodes.get(id)?.item).filter(Boolean);
      const own = ownNames(tests, id => nodes.get(id)?.item.label);
      const rows = tests.map((item, index) => ({ label: own[index], item }))
        .sort((a, b) => byName(a.item, b.item));
      const row = (await choose({ placeholder: say('Select a test to run'), items: rows }))?.chosen?.[0];
      if (!row) return;
      const { item } = row, id = item.extId, can = abilities(item), state = latest(id)?.computedState;
      const run = group => () => action({ op: 'runTests', args: [group, [id]] });
      const items = [
        can.run && { label: say('Run Test'), act: run('run') },
        can.debug && { label: say('Debug Test'), act: run('debug') },
        can.coverage && { label: say('Run with Coverage'), act: run('coverage') },
        can.other && { label: say('Execute Using Profile...'), act: () => action({ op: 'runUsing', id }) },
        isFailedState(state) && { label: say('Peek Error'), act: () => execute('vscode.peekTestError', [id]) },
        state === State.Running && { label: say('Cancel Test Run'), act: () => action({ op: 'cancel' }) },
        { label: say('Reveal in Test Explorer'), act: () => execute('vscode.revealTestInExplorer', [id]) },
      ].filter(Boolean);
      (await choose({ placeholder: row.label, items }))?.chosen?.[0]?.act();
    },
    stop() { clearTimeout(timer); },
  };
}
