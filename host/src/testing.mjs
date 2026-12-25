import { editorCoverage } from './testing-coverage.mjs';
import { testHistory, deserializeTest, deserializeMessage } from './testing-history.mjs';
import { resultFeed } from './testing-results.mjs';
import { testFilter } from './testing-filter.mjs';
import { testMenus } from './testing-menus.mjs';
import { continuousTesting } from './continuous-testing.mjs';
import { testingProfiles, byDefault } from './testing-profiles.mjs';
import { testCommands, targetsOf, testsIn } from './test-commands.mjs';
import { outermost, testsAt } from './tests-here.mjs';
import { testMarks } from './test-marks.mjs';
import { resourceOf } from './texts.mjs';
import { randomUUID } from 'node:crypto';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { WellDefinedPrefixTree } from 'vs/base/common/prefixTree.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { maxPriority } from 'vs/workbench/contrib/testing/common/testingStates.js';
import { TestResultState as State, TestDiffOpType as Op, TestItemExpandState as Expand, TestRunProfileBitset as Group,
  TestControllerCapability as Can,
  testResultStateToContextValues } from 'vs/workbench/contrib/testing/common/testTypes.js';

const text = value => typeof value === 'string' ? value : value?.value ?? '';
const under = (root, id) => root === id || TestId.isChild(root, id);

export function createTesting({ ext, activate, send, dispatch, request, menus, places, storage, execute, choose, openTexts }) {
  const api = ext.ExtHostTesting;
  const controllers = new Map();
  const nodes = new Map();
  const expanded = new Set();
  const runs = new Map();
  const results = new Map();
  let opening;
  let opened = false;
  let observing = false;
  let timer;
  let lastContinuous;
  let lastAvailable;
  let hidden;
  let refreshing = false;
  // What conditions ask about the extensions with tests.
  function tell() {
    menus.setContext('testing.providerCount', controllers.size);
    menus.setContext('testing.canRefresh', [...controllers.values()].some(({ capabilities }) => capabilities & Can.Refresh));
    menus.setContext('testing.isRefreshing', refreshing);
  }
  const history = testHistory({ api, dispatch, request, changed });
  const editor = editorCoverage({ api, send, controllers, history });
  const continuous = continuousTesting({ api, controllers, nodes, request, changed, dispatch,
    tell(text) { report(text, 'error'); } });
  const filter = testFilter();
  let shownStates = new Map();
  const rowMenus = testMenus({ places, controllers, nodes, watch: id => history.selected ? undefined : continuous.state(id),
    tree: () => ({ nodes: history.selected?.nodes ?? nodes, states: shownStates }) });
  const marks = testMarks({ api, nodes, controllers, menu: rowMenus.gutter, open: openTexts, send, dispatch, choose, execute, action });
  const feed = resultFeed({ send, menus: rowMenus, runnable: id => ({ run: !!defaultProfiles(id).length, debug: !!defaultProfiles(id, Group.Debug).length }) });
  const runProfiles = testingProfiles({ api, controllers, storage, dispatch, request, menus,
    changed() { continuous.reconcile(); editor.reconcile(); changed(); } });
  const profilesOf = id => [...controllers.get(id)?.profiles.values() ?? []].sort(byDefault);
  const own = testCommands({ api, nodes, execute, request, send, choose,
    profiles: () => [...controllers].map(([controllerId, { label }]) => ({ controllerId, label, profiles: profilesOf(controllerId) })),
    async runTargets(targets, group) {
      history.live();
      if (targets.length) await run({ targets, group });
      else report('No matching test profile found.');
    },
    profilesOf,
    async unfold(id) {
      if (!nodes.has(id) || expanded.has(id)) return;
      expanded.add(id);
      await api.$expandTest(id, 0);
    },
    discover: open,
    publish() {
      clearTimeout(timer);
      publish();
    } });

  function defaultProfiles(id, group = Group.Run) {
    const profiles = controllers.get(TestId.root(id))?.profiles;
    if (!profiles) return [];
    const available = [...profiles.values()].filter(p => p.group === group
      && (!p.tag || TestId.isRoot(id) || nodes.get(id)?.item.tags?.includes(p.tag)));
    const selected = available.filter(p => p.isDefault);
    return selected.length ? selected : available.sort(byDefault).slice(0, 1);
  }

  function report(text, level = 'info') { send({ type: 'message', level, text }); }

  // Coalesce bursts of discovery diffs and state/output changes into a single frame.
  function changed() {
    timer ??= setTimeout(publish, 50);
    marks.changed();
  }

  function publish() {
    timer = undefined;
    feed.flush();
    runProfiles.publish();
    continuous.reconcile();
    const past = history.selected;
    const tree = past?.nodes ?? nodes;
    const visible = past?.states ?? results;
    const open = past?.expanded ?? expanded;
    const children = new Map();
    for (const { item } of tree.values()) {
      const parent = TestId.parentId(item.extId);
      if (!children.has(parent)) children.set(parent, []);
      children.get(parent).push(item);
    }
    // Reflect descendant failures and active runs even when a suite is folded.
    const states = new Map();
    for (const [id, result] of visible) {
      for (let key = id; key !== undefined; key = TestId.parentId(key)) {
        states.set(key, maxPriority(states.get(key) ?? State.Unset, result.state));
      }
    }
    const shown = filter.active ? filter.visible({ nodes: tree, children, states }) : undefined;
    hidden = shown && [...tree.keys()].filter(id => !shown.has(id) && shown.has(TestId.parentId(id)));
    shownStates = states;
    rowMenus.begin();
    const items = [];
    function visit(parent, depth) {
      const group = children.get(parent);
      if (!group) return;
      group.sort((a, b) => (a.sortText ?? a.label).localeCompare(b.sortText ?? b.label));
      for (const item of group) {
        const id = item.extId;
        if (shown && !shown.has(id)) continue;
        const uri = URI.revive(item.uri);
        const expandable = children.has(id) || (!past && nodes.get(id).expand !== Expand.NotExpandable);
        const result = visible.get(id), state = testResultStateToContextValues[states.get(id) ?? State.Unset];
        items.push({ id, menu: rowMenus.item(id, item, state), watch: past ? undefined : continuous.state(id), label: item.label, description: item.description, depth, expandable,
          expanded: open.has(id), runnable: !past && defaultProfiles(id).length > 0,
          debugs: !past && defaultProfiles(id, Group.Debug).length > 0, covers: !past && defaultProfiles(id, Group.Coverage).length > 0, error: text(item.error),
          path: uri?.scheme === 'file' ? uri.fsPath : undefined,
          line: (item.range?.startLineNumber ?? 1) - 1, column: (item.range?.startColumn ?? 1) - 1,
          state, duration: result?.duration });
        if (open.has(id)) visit(id, depth + 1);
      }
    }
    visit(undefined, 0);
    const watching = continuous.active;
    const canWatch = continuous.available;
    if (watching !== lastContinuous) menus.setContext('testing.isContinuousModeOn', watching);
    if (canWatch !== lastAvailable) menus.setContext('testing.supportsContinuousRun', canWatch);
    lastContinuous = watching;
    lastAvailable = canWatch;
    rowMenus.flush();
    send({ type: 'testing', snapshot: { items, running: runs.size > 0, watching, canWatch,
      historySize: history.size, historical: past && { id: past.id, title: past.title, time: past.time, summary: past.summary } } });
  }

  function clear(root, removing = false) {
    for (const id of results.keys()) if (under(root, id)) results.delete(id);
    if (removing) {
      for (const id of nodes.keys()) if (under(root, id)) {
        nodes.delete(id);
        expanded.delete(id);
      }
    }
  }

  function start(id, options, source) {
    for (const target of options.targets) for (const root of target.testIds) clear(root);
    editor.begin(id, options);
    const running = history.begin(id, options, source);
    feed.begin(id, running.result, options);
    marks.began(running.result);
    running.result.onChange(({ item }) => {
      feed.touch(id, item.item.extId);
      if (item.retired || !controllers.has(TestId.root(item.item.extId))) return;
      results.set(item.item.extId, { run: id, state: item.ownComputedState, duration: item.ownDuration });
    });
    runs.set(id, running);
    changed();
  }

  function finish(id) {
    const entry = runs.get(id);
    if (!entry) return;
    runs.delete(id);
    continuous.finished(id);
    history.finish(entry);
    feed.finish(id);
    marks.finished();
    editor.finish(id, entry.source?.token.isCancellationRequested);
    changed();
  }

  async function run({ targets, exclude = [], group = Group.Run }, token) {
    const id = randomUUID();
    const source = new CancellationTokenSource(token);
    start(id, { targets, exclude, group }, source);
    try {
      const requests = targets.map(target => ({
        ...target, runId: id, excludeExtIds: exclude.length ? [...nodes.keys()].filter(key =>
          TestId.root(key) === target.controllerId && (exclude.includes(key) || exclude.includes(TestId.localId(key)))) : [],
      }));
      const replies = await api.$runControllerTests(requests, source.token);
      for (const reply of replies) {
        if (reply.error) report('An error occurred attempting to run tests: ' + reply.error, 'error');
      }
      return id;
    } finally {
      finish(id);
      source.dispose();
    }
  }

  async function discover() {
    await activate('onView:workbench.view.testing');
    opened = true;
    await Promise.all([...controllers.keys()].map(root => api.$expandTest(root, 0)));
  }

  // A palette command can arrive during initial view activation. Share the
  // same expansion so the handler sees discovered roots exactly once.
  function open() {
    return opening ??= discover().catch(error => {
      opening = undefined;
      opened = false;
      throw error;
    });
  }

  const commands = new Map([
    ['testing.runAll', 'run'], ['testing.debugAll', 'debug'], ['testing.coverageAll', 'coverage'],
    ['testing.coverageFilterToTest', 'filterCoverage'], ['testing.coverageFilterToTestInEditor', 'filterCoverageEditor'],
    ['testing.startContinuousRun', 'watch'], ['testing.stopContinuousRun', 'unwatch'],
    ['testing.startContinuousRunFromExtension', 'apiStart'], ['testing.stopContinuousRunFromExtension', 'apiStop'],
    ['testing.showHistory', 'history'],
    ['testing.clearTestResults', 'clear'], ['testing.reRunLastRun', 'rerun'], ['testing.debugLastRun', 'debugAgain'],
    ['testing.coverageLastRun', 'coverageAgain'],
    ['testing.reRunFailedFromLastRun', 'failed'], ['testing.debugFailedFromLastRun', 'debugFailed'],
    ['testing.cancelRun', 'cancel'], ['testing.refreshTests', 'refresh'],
    ['testing.configureProfile', 'configureProfile'], ['testing.selectDefaultTestProfiles', 'defaultProfiles'],
    ...[...own.commands.keys()].map(id => [id, id]),
  ]);
  const groups = new Map([['run', Group.Run], ['debug', Group.Debug], ['coverage', Group.Coverage]]);

  async function action({ op, id, args, request: sequence, test, view }) {
    if (op === 'coverageDetails') return editor.load(id, sequence, test, view === true);
    if (op === 'filterCoverage' || op === 'filterCoverageEditor') {
      return send({ type: 'testCoverageFilter', inEditor: op === 'filterCoverageEditor' });
    }
    if (op === 'cancelCoverage') return editor.cancel();
    if (op === 'closeCoverage') return editor.hide();
    if (op === 'openCoverage') return editor.show() || report('Run tests with coverage first.');
    if (op === 'apiStart' || op === 'apiStop') return continuous.fromExtension(op, args);
    if (op === 'unwatch') return continuous.stop(id);
    if (op === 'history') {
      await history.pick();
      if (history.selected) editor.hide();
      return;
    }
    if (op === 'live') return history.live();
    if (op === 'clear') {
      editor.clear();
      history.clear();
      feed.clear();
      marks.clear();
      for (const [key, result] of results) if (!runs.has(result.run)) results.delete(key);
      return;
    }
    if (op === 'toggle' && history.selected) {
      const open = history.selected.expanded;
      if (!open.delete(id)) open.add(id);
      changed();
      return;
    }
    if (op === 'filter') {
      filter.set(args[0]);
      return changed();
    }
    if (op === 'cancel') {
      editor.clear();
      for (const [run, { source }] of runs) {
        if (id && id !== run) continue;
        if (source) source.cancel();
        else dispatch(api.$cancelExtensionTestRun(run, undefined));
      }
      return;
    }
    if (op === 'runTests') return own.runTests(marks.chosen(args[1]), groups.get(args[0]));
    if (op === 'runUsing') return own.runUsing(id);
    if (op === 'moreTests') return marks.pick(args);
    if (own.commands.has(op)) return own.commands.get(op)(...args);
    const discovery = open();
    if (op === 'watch' || op === 'watchUsing') return continuous.choose(id, discovery, op === 'watchUsing');
    await discovery;
    if (op === 'configureProfile' || op === 'defaultProfiles') {
      return runProfiles.pick(op === 'configureProfile', args?.[0]);
    }
    const debug = op === 'debugAgain' || op === 'debugFailed';
    if (debug || op === 'rerun' || op === 'failed' || op === 'coverageAgain') {
      if (runs.size) return;
      const key = id ?? args?.[0];
      const previous = key ? history.byId(key) : history.latest;
      history.live();
      if (!previous) return report('No previous test run.');
      const group = debug ? Group.Debug : op === 'coverageAgain' ? Group.Coverage : previous.request.group;
      const same = group === previous.request.group;
      const failed = [...previous.states].filter(([, r]) => r.state === State.Failed || r.state === State.Errored)
        .map(([id]) => id);
      const targets = [];
      for (const original of previous.request.targets) {
        const controllerId = original.controllerId;
        const testIds = (op === 'failed' || op === 'debugFailed' ? failed.filter(id => original.testIds.some(root => under(root, id)))
          : original.testIds).filter(id => nodes.has(id));
        const profileId = (same ? original.profileId : undefined) ?? defaultProfiles(testIds[0] ?? controllerId, group)[0]?.profileId;
        if (testIds.length && controllers.get(controllerId)?.profiles.has(profileId)) {
          targets.push({ controllerId, profileId, testIds });
        }
      }
      if (!targets.length) return report('No matching tests to rerun.');
      return run({ ...previous.request, targets, group });
    }
    if (op === 'toggle' && nodes.has(id)) {
      if (!expanded.delete(id)) {
        expanded.add(id);
        await api.$expandTest(id, 0);
      }
    } else if (op === 'refresh') {
      refreshing = true;
      tell();
      try { await Promise.all([...controllers.keys()].map(root => api.$refreshTests(root, CancellationToken.None))); }
      finally {
        refreshing = false;
        tell();
      }
    } else if (groups.has(op) && args?.[0]?.file) {
      const { file, line, column, under } = args[0], group = groups.get(op);
      const tests = (await testsIn(resourceOf(file), api, nodes, under))
        .filter(({ extId }) => defaultProfiles(extId, group).length);
      const found = line ? testsAt(tests, line, column) : outermost(tests);
      const place = under ? 'in the selected file or folder' : line ? 'here' : 'in this file';
      if (!found.length) return report(`No tests found ${place}`);
      history.live();
      await run({ targets: targetsOf(found, group, profilesOf), group });
    } else if (groups.has(op) && !runs.size) {
      history.live();
      const targets = [];
      for (const key of id ? [id] : controllers.keys()) {
        if (!nodes.has(key)) continue;
        for (const { controllerId, profileId } of defaultProfiles(key, groups.get(op))) {
          targets.push({ controllerId, profileId, testIds: [key] });
        }
      }
      const exclude = args?.[0]?.visible ? hidden : undefined;
      if (targets.length) await run({ targets, exclude, group: groups.get(op) });
      else report('No matching test profile found.');
    }
    changed();
  }

  const service = {
    ...runProfiles.service,
    $registerTestController(id, label, capabilities) {
      controllers.set(id, { label, capabilities, profiles: new Map() });
      tell();
      expanded.add(id);
      if (opened) dispatch(api.$expandTest(id, 0));
    },
    $updateController(id, patch) {
      if (controllers.has(id)) Object.assign(controllers.get(id), patch);
      tell();
      if (patch.label && nodes.has(id)) nodes.get(id).item.label = patch.label;
      changed();
    },
    $unregisterTestController(id) {
      continuous.stop(id);
      controllers.delete(id);
      tell();
      clear(id, true);
      if (observing) dispatch(api.$acceptDiff([{ op: Op.Remove, itemId: id }]));
      runProfiles.invalidate();
    },
    $subscribeToDiffs() {
      observing = true;
      dispatch(api.$acceptDiff([...nodes.values()].map(item => ({ op: Op.Add, item }))));
    },
    $unsubscribeFromDiffs() { observing = false; },
    $publishDiff(id, diff) {
      if (!controllers.has(id)) return;
      for (const { op, item, itemId, uri, docv } of diff) {
        if (op === Op.DocumentSynced) marks.synced(uri, docv);
        if (op === Op.Add) nodes.set(item.item.extId, item);
        if (op === Op.Update) {
          const node = nodes.get(item.extId);
          if (!node) continue;
          node.expand = item.expand ?? node.expand;
          Object.assign(node.item, item.item);
        }
        if (op === Op.Remove) continuous.stop(itemId);
        if (op === Op.Remove) clear(itemId, true);
        if (op === Op.Retire) service.$markTestRetired([itemId]);
      }
      if (observing) dispatch(api.$acceptDiff(diff));
      changed();
    },
    $markTestRetired(ids) {
      editor.clear();
      const retired = ids && new WellDefinedPrefixTree();
      if (ids) for (const id of ids) retired.insert(TestId.fromString(id).path, undefined);
      marks.retire(retired);
      if (ids) for (const id of ids) clear(id);
      else results.clear();
      changed();
    },
    async $runTests(req, token) {
      // Newly created tests may still be queued in the controller's diff,
      // including exclusions we must resolve against the full test IDs.
      await api.$syncTests();
      return token.isCancellationRequested ? '' : run(req, token);
    },
    $startedExtensionTestRun(req) {
      continuous.started(req);
      start(req.id, { ...req, group: req.profile?.group ?? Group.Run,
        targets: [{ controllerId: req.controllerId, profileId: req.profile?.id, testIds: req.include }] });
    },
    $finishedExtensionTestRun: finish,
    $startedTestRunTask(id, task) {
      runs.get(id)?.result.addTask(task);
      feed.touch(id);
      changed();
    },
    $finishedTestRunTask(id, task) {
      runs.get(id)?.result.markTaskComplete(task);
      feed.touch(id);
      changed();
    },
    $applyTestRunUpdates(controller, id, updates) {
      // Code OSS 1.150 batches these four calls on the wire.
      for (const entry of updates.value) {
        const { taskId, testId } = entry;
        switch (entry.type) {
          case 'tests': service.$addTestsToRun(controller, id, entry.tests); break;
          case 'state': service.$updateTestStateInRun(id, taskId, testId, entry.state, entry.duration); break;
          case 'messages': service.$appendTestMessagesInRun(id, taskId, testId, entry.messages); break;
          case 'output': service.$appendOutputToRun(id, taskId, entry.output, entry.location, testId); break;
        }
      }
    },
    $addTestsToRun(controller, id, tests) {
      const live = runs.get(id)?.result;
      if (!live || !tests.length) return;
      live.addTestChainToRun(controller, tests.map(deserializeTest));
      if (!controllers.has(controller)) return;
      for (const item of tests) {
        if (!nodes.has(item.extId)) nodes.set(item.extId, { item, expand: Expand.NotExpandable });
      }
      changed();
    },
    $updateTestStateInRun(id, task, testId, state, duration) {
      runs.get(id)?.result.updateState(testId, task, state, duration);
      changed();
    },
    $appendTestMessagesInRun(id, task, testId, messages) {
      const live = runs.get(id)?.result;
      if (!live) return;
      for (const m of messages) {
        live.appendMessage(testId, task, deserializeMessage(m));
        feed.message(id, task, testId, m);
      }
      changed();
    },
    $appendOutputToRun(id, task, output, location, testId) {
      const entry = runs.get(id);
      if (!entry) return;
      feed.output(id, task, output.toString(), testId);
      changed();
      // Keep located output in the live result without duplicating an
      // unbounded process log. The editor has the rolling tail.
      if (!location && !testId) return;
      const data = typeof output === 'string' ? VSBuffer.fromString(output) : output;
      entry.locatedBytes = (entry.locatedBytes ?? 0) + data.byteLength + 1;
      if (entry.locatedBytes <= 65536) entry.result.appendOutput(data, task, location && {
        uri: URI.revive(location.uri), range: Range.lift(location.range),
      }, testId);
    },
    $appendCoverage(id, task, coverage) {
      const run = runs.get(id);
      if (!run) return;
      const kept = editor.report(id, task, coverage, run.result.tasks.find(t => t.id === task)?.name);
      if (!run.coverage.has(task)) run.coverage.set(task, new Map());
      run.coverage.get(task).set(URI.revive(coverage.uri).toString(), coverage.id);
      if (kept) feed.covered(id, task);
      changed();
    },
    $getCoverageDetails: history.details,
  };
  return { service, action, commands, opened: marks.sync, shutdown() { marks.stop(); editor.clear(); continuous.stop(); } };
}
