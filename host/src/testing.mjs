import { editorCoverage } from './testing-coverage.mjs';
import { testHistory, deserializeTest, deserializeMessage } from './testing-history.mjs';
import { continuousTesting } from './continuous-testing.mjs';
import { testingProfiles, byDefault } from './testing-profiles.mjs';
import { randomUUID } from 'node:crypto';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { WellDefinedPrefixTree } from 'vs/base/common/prefixTree.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { maxPriority } from 'vs/workbench/contrib/testing/common/testingStates.js';
import { TestResultState as State, TestDiffOpType as Op, TestItemExpandState as Expand, TestRunProfileBitset as Group,
  testResultStateToContextValues } from 'vs/workbench/contrib/testing/common/testTypes.js';

const text = value => typeof value === 'string' ? value : value?.value ?? '';
const under = (root, id) => root === id || TestId.isChild(root, id);

export function createTesting({ ext, activate, send, dispatch, request, menus, storage }) {
  const api = ext.ExtHostTesting;
  const controllers = new Map();
  const nodes = new Map();
  const expanded = new Set();
  const runs = new Map();
  const results = new Map();
  let output = '';
  let opening;
  let opened = false;
  let observing = false;
  let timer;
  let lastContinuous;
  let lastAvailable;
  const history = testHistory({ api, dispatch, request, changed });
  const editor = editorCoverage({ api, send, controllers, history });
  const continuous = continuousTesting({ api, controllers, nodes, request, changed, append, dispatch });
  const runProfiles = testingProfiles({ api, controllers, storage, dispatch, request, menus,
    changed() { continuous.reconcile(); editor.reconcile(); changed(); } });

  function defaultProfiles(id, group = Group.Run) {
    const profiles = controllers.get(TestId.root(id))?.profiles;
    if (!profiles) return [];
    const available = [...profiles.values()].filter(p => p.group === group
      && (!p.tag || TestId.isRoot(id) || nodes.get(id)?.item.tags?.includes(p.tag)));
    const selected = available.filter(p => p.isDefault);
    return selected.length ? selected : available.sort(byDefault).slice(0, 1);
  }

  // Coalesce bursts of discovery diffs and state/output changes into a single frame.
  function changed() {
    timer ??= setTimeout(publish, 50);
  }

  function publish() {
    timer = undefined;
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
    const items = [];
    function visit(parent, depth) {
      const group = children.get(parent);
      if (!group) return;
      group.sort((a, b) => (a.sortText ?? a.label).localeCompare(b.sortText ?? b.label));
      for (const item of group) {
        const id = item.extId;
        const uri = URI.revive(item.uri);
        const expandable = children.has(id) || (!past && nodes.get(id).expand !== Expand.NotExpandable);
        const result = visible.get(id);
        items.push({ id, watch: past ? undefined : continuous.state(id), label: item.label, description: item.description, depth, expandable,
          expanded: open.has(id), runnable: !past && defaultProfiles(id).length > 0, error: text(item.error),
          path: uri?.scheme === 'file' ? uri.fsPath : undefined,
          line: (item.range?.startLineNumber ?? 1) - 1, column: (item.range?.startColumn ?? 1) - 1,
          state: testResultStateToContextValues[states.get(id) ?? State.Unset], duration: result?.duration });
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
    send({ type: 'testing', snapshot: { items, running: runs.size > 0, watching, canWatch,
      historySize: history.size, historical: past && { id: past.id, title: past.title, time: past.time, summary: past.summary },
      output: past?.output ?? output } });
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

  function append(value, runId) {
    const entry = runs.get(runId);
    if (entry) entry.output = (entry.output + value).slice(-65536).toWellFormed();
    output = (output + value).slice(-65536).toWellFormed();
    changed();
  }

  function start(id, options, source) {
    if (!runs.size) output = '';
    for (const target of options.targets) for (const root of target.testIds) clear(root);
    editor.begin(id, options);
    const running = history.begin(id, options, source);
    running.result.onChange(({ item }) => {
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
      for (const reply of replies) if (reply.error) append(reply.error + '\n', id);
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

  const commands = new Map([
    ['testing.runAll', 'run'], ['testing.debugAll', 'debug'], ['testing.coverageAll', 'coverage'],
    ['testing.coverageFilterToTest', 'filterCoverage'], ['testing.coverageFilterToTestInEditor', 'filterCoverageEditor'],
    ['testing.startContinuousRun', 'watch'], ['testing.stopContinuousRun', 'unwatch'],
    ['testing.startContinuousRunFromExtension', 'apiStart'], ['testing.stopContinuousRunFromExtension', 'apiStop'],
    ['testing.showHistory', 'history'], ['testing.showMostRecentOutput', 'live'],
    ['testing.clearTestResults', 'clear'], ['testing.reRunLastRun', 'rerun'],
    ['testing.reRunFailedFromLastRun', 'failed'],
    ['testing.cancelRun', 'cancel'], ['testing.refreshTests', 'refresh'],
    ['testing.configureProfile', 'configureProfile'], ['testing.selectDefaultTestProfiles', 'defaultProfiles'],
  ]);
  const groups = new Map([['run', Group.Run], ['debug', Group.Debug], ['coverage', Group.Coverage]]);

  async function action({ op, id, args, request: sequence, test }) {
    if (op === 'coverageDetails') return editor.load(id, sequence, test);
    if (op === 'filterCoverage' || op === 'filterCoverageEditor') {
      return send({ type: 'testCoverageFilter', inEditor: op === 'filterCoverageEditor' });
    }
    if (op === 'cancelCoverage') return editor.cancel();
    if (op === 'closeCoverage') return editor.clear();
    if (op === 'apiStart' || op === 'apiStop') return continuous.fromExtension(op, args);
    if (op === 'unwatch') return continuous.stop(id);
    if (op === 'history') {
      await history.pick();
      if (history.selected) editor.clear();
      return;
    }
    if (op === 'live') return history.live();
    if (op === 'clear') {
      editor.clear();
      history.clear();
      for (const [key, result] of results) if (!runs.has(result.run)) results.delete(key);
      if (!runs.size) output = '';
      return;
    }
    if (op === 'toggle' && history.selected) {
      const open = history.selected.expanded;
      if (!open.delete(id)) open.add(id);
      changed();
      return;
    }
    if (op === 'cancel') {
      editor.clear();
      for (const [run, { source }] of runs) {
        if (source) source.cancel();
        else dispatch(api.$cancelExtensionTestRun(run, undefined));
      }
      return;
    }
    // A palette command can arrive during initial view activation. Share the
    // same expansion so the handler sees discovered roots exactly once.
    opening ??= discover().catch(error => {
      opening = undefined;
      opened = false;
      throw error;
    });
    if (op === 'watch' || op === 'watchUsing') return continuous.choose(id, opening, op === 'watchUsing');
    await opening;
    if (op === 'configureProfile' || op === 'defaultProfiles') {
      return runProfiles.pick(op === 'configureProfile', args?.[0]);
    }
    if (op === 'rerun' || op === 'failed') {
      if (runs.size) return;
      const key = id ?? args?.[0];
      const previous = key ? history.byId(key) : history.latest;
      history.live();
      if (!previous) return append('No previous test run.\n');
      const failed = [...previous.states].filter(([, r]) => r.state === State.Failed || r.state === State.Errored)
        .map(([id]) => id);
      const targets = [];
      for (const original of previous.request.targets) {
        const controllerId = original.controllerId;
        const testIds = (op === 'failed' ? failed.filter(id => original.testIds.some(root => under(root, id)))
          : original.testIds).filter(id => nodes.has(id));
        const profileId = original.profileId ?? defaultProfiles(testIds[0] ?? controllerId)[0]?.profileId;
        if (testIds.length && controllers.get(controllerId)?.profiles.has(profileId)) {
          targets.push({ controllerId, profileId, testIds });
        }
      }
      if (!targets.length) return append('No matching tests to rerun.\n');
      return run({ ...previous.request, targets });
    }
    if (op === 'toggle' && nodes.has(id)) {
      if (!expanded.delete(id)) {
        expanded.add(id);
        await api.$expandTest(id, 0);
      }
    } else if (op === 'refresh') {
      await Promise.all([...controllers.keys()].map(root => api.$refreshTests(root, CancellationToken.None)));
    } else if (groups.has(op) && !runs.size) {
      history.live();
      const targets = [];
      for (const key of id ? [id] : controllers.keys()) {
        if (!nodes.has(key)) continue;
        for (const { controllerId, profileId } of defaultProfiles(key, groups.get(op))) {
          targets.push({ controllerId, profileId, testIds: [key] });
        }
      }
      if (targets.length) await run({ targets, group: groups.get(op) });
      else append('No matching test profile found.\n');
    }
    changed();
  }

  const service = {
    ...runProfiles.service,
    $registerTestController(id, label) {
      controllers.set(id, { label, profiles: new Map() });
      expanded.add(id);
      if (opened) dispatch(api.$expandTest(id, 0));
    },
    $updateController(id, patch) {
      if (patch.label && controllers.has(id)) controllers.get(id).label = patch.label;
      if (patch.label && nodes.has(id)) nodes.get(id).item.label = patch.label;
      changed();
    },
    $unregisterTestController(id) {
      continuous.stop(id);
      controllers.delete(id);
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
      for (const { op, item, itemId } of diff) {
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
      for (const { result } of runs.values()) result.markRetired(retired);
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
      if (runs.has(id) && task.name) append(task.name + '\n', id);
    },
    $finishedTestRunTask(id, task) {
      runs.get(id)?.result.markTaskComplete(task);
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
        append((nodes.get(testId)?.item.label ?? TestId.localId(testId)) + ': ' + text(m.message) + '\n', id);
        if (m.expected !== undefined) append('Expected: ' + m.expected + '\n', id);
        if (m.actual !== undefined) append('Actual: ' + m.actual + '\n', id);
      }
    },
    $appendOutputToRun(id, task, output, location, testId) {
      const entry = runs.get(id);
      if (!entry) return;
      append(output.toString(), id);
      // Keep located output in the live result without duplicating an
      // unbounded process log. The UI above always shows the rolling tail.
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
      editor.report(id, task, coverage, run.result.tasks.find(t => t.id === task)?.name);
      if (!run.coverage.has(task)) run.coverage.set(task, new Map());
      run.coverage.get(task).set(URI.revive(coverage.uri).toString(), coverage.id);
      const counts = ['statement', 'branch', 'declaration'].filter(kind => coverage[kind]).map(kind =>
        coverage[kind].covered + '/' + coverage[kind].total + ' ' + (kind === 'branch' ? 'branches' : kind + 's'));
      append(URI.revive(coverage.uri).path + ' — ' + counts.join(', ') + '\n', id);
    },
    $getCoverageDetails: history.details,
  };
  return { service, action, commands, shutdown() { editor.clear(); continuous.stop(); } };
}
