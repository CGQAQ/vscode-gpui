import { testHistory, deserializeTest, deserializeMessage } from './testing-history.mjs';
import { continuousTesting } from './continuous-testing.mjs';
import { randomUUID } from 'node:crypto';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { maxPriority } from 'vs/workbench/contrib/testing/common/testingStates.js';
import { TestResultState as State, TestDiffOpType as Op, TestItemExpandState as Expand, TestRunProfileBitset as Group,
  testResultStateToContextValues } from 'vs/workbench/contrib/testing/common/testTypes.js';

const text = value => typeof value === 'string' ? value : value?.value ?? '';
const under = (root, id) => root === id || TestId.isChild(root, id);

export function createTesting({ ext, activate, send, dispatch, request, menus }) {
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
  const continuous = continuousTesting({ api, controllers, nodes, request, changed, append, dispatch });

  function profile(id, group = Group.Run) {
    const profiles = controllers.get(TestId.root(id))?.profiles;
    if (!profiles) return;
    const available = [...profiles.values()].filter(p => p.group === group
      && (!p.tag || TestId.isRoot(id) || nodes.get(id)?.item.tags?.includes(p.tag)));
    return available.find(p => p.isDefault) ?? available[0];
  }

  // Coalesce bursts of discovery diffs and state/output changes into a single frame.
  function changed() {
    timer ??= setTimeout(publish, 50);
  }

  function publish() {
    timer = undefined;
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
          expanded: open.has(id), runnable: !past && !!profile(id), error: text(item.error),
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

  function update(run, entry) {
    const live = runs.get(run)?.result;
    if (!live) return;
    const { testId, state, duration, messages, output } = entry;
    switch (entry.type) {
      case 'tests':
        if (entry.tests.length) live.addTestChainToRun(TestId.root(entry.tests[0].extId), entry.tests.map(deserializeTest));
        for (const item of entry.tests) {
          if (!nodes.has(item.extId)) nodes.set(item.extId, { item, expand: Expand.NotExpandable });
        }
        break;
      case 'state':
        live.updateState(testId, entry.taskId, state, duration);
        break;
      case 'messages':
        for (const m of messages) {
          live.appendMessage(testId, entry.taskId, deserializeMessage(m));
          append((nodes.get(testId)?.item.label ?? TestId.localId(testId)) + ': ' + text(m.message) + '\n', run);
          if (m.expected !== undefined) append('Expected: ' + m.expected + '\n', run);
          if (m.actual !== undefined) append('Actual: ' + m.actual + '\n', run);
        }
        break;
      case 'output': append(output.toString(), run); break;
    }
    changed();
  }

  function start(id, options, source) {
    if (!runs.size) output = '';
    for (const target of options.targets) for (const root of target.testIds) clear(root);
    const running = history.begin(id, options, source);
    running.result.onChange(({ item }) => {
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
    ['testing.startContinuousRun', 'watch'], ['testing.stopContinuousRun', 'unwatch'],
    ['testing.startContinuousRunFromExtension', 'apiStart'], ['testing.stopContinuousRunFromExtension', 'apiStop'],
    ['testing.showHistory', 'history'], ['testing.showMostRecentOutput', 'live'],
    ['testing.clearTestResults', 'clear'], ['testing.reRunLastRun', 'rerun'],
    ['testing.reRunFailedFromLastRun', 'failed'],
    ['testing.cancelRun', 'cancel'], ['testing.refreshTests', 'refresh'],
  ]);
  const groups = new Map([['run', Group.Run], ['debug', Group.Debug], ['coverage', Group.Coverage]]);

  async function action({ op, id, args }) {
    if (op === 'apiStart' || op === 'apiStop') return continuous.fromExtension(op, args);
    if (op === 'unwatch') return continuous.stop(id);
    if (op === 'history') return history.pick();
    if (op === 'live') return history.live();
    if (op === 'clear') {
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
        const profileId = original.profileId ?? profile(testIds[0] ?? controllerId)?.profileId;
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
        const choice = profile(key, groups.get(op));
        if (choice && nodes.has(key)) targets.push({
          controllerId: choice.controllerId, profileId: choice.profileId, testIds: [key],
        });
      }
      if (targets.length) await run({ targets, group: groups.get(op) });
      else append('No matching test profile found.\n');
    }
    changed();
  }

  const service = {
    $registerTestController(id) {
      controllers.set(id, { profiles: new Map() });
      expanded.add(id);
      if (opened) dispatch(api.$expandTest(id, 0));
    },
    $updateController(id, patch) {
      if (patch.label && nodes.has(id)) nodes.get(id).item.label = patch.label;
      changed();
    },
    $unregisterTestController(id) {
      continuous.stop(id);
      controllers.delete(id);
      clear(id, true);
      if (observing) dispatch(api.$acceptDiff([{ op: Op.Remove, itemId: id }]));
      changed();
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
        if (op === Op.Remove || op === Op.Retire) clear(itemId, op === Op.Remove);
      }
      if (observing) dispatch(api.$acceptDiff(diff));
      changed();
    },
    $markTestRetired(ids) {
      if (ids) for (const id of ids) clear(id);
      else results.clear();
      changed();
    },
    $publishTestRunProfile(profile) {
      controllers.get(profile.controllerId)?.profiles.set(profile.profileId, profile);
      changed();
    },
    $updateTestRunConfig(id, profile, patch) {
      const found = controllers.get(id)?.profiles.get(profile);
      if (found) Object.assign(found, patch);
      continuous.reconcile();
      changed();
    },
    $removeTestProfile(id, profile) {
      controllers.get(id)?.profiles.delete(profile);
      continuous.reconcile();
      changed();
    },
    $runTests: run,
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
      for (const entry of updates.value) update(id, entry);
    },
    $addTestsToRun(controller, id, tests) { update(id, { type: 'tests', tests }); },
    $updateTestStateInRun(id, task, testId, state, duration) {
      update(id, { type: 'state', taskId: task, testId, state, duration });
    },
    $appendTestMessagesInRun(id, task, testId, messages) {
      update(id, { type: 'messages', taskId: task, testId, messages });
    },
    $appendOutputToRun(id, task, output) { update(id, { type: 'output', output }); },
    $appendCoverage(id, task, coverage) {
      const run = runs.get(id);
      if (!run) return;
      if (!run.coverage.has(task)) run.coverage.set(task, new Map());
      run.coverage.get(task).set(URI.revive(coverage.uri).toString(), coverage.id);
      const counts = ['statement', 'branch', 'declaration'].filter(kind => coverage[kind]).map(kind =>
        coverage[kind].covered + '/' + coverage[kind].total + ' ' + (kind === 'branch' ? 'branches' : kind + 's'));
      append(URI.revive(coverage.uri).path + ' — ' + counts.join(', ') + '\n', id);
    },
    $getCoverageDetails: history.details,
  };
  return { service, action, commands, shutdown: () => continuous.stop() };
}
