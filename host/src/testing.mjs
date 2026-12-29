import { editorCoverage } from './testing-coverage.mjs';
import { testHistory, deserializeTest, deserializeMessage } from './testing-history.mjs';
import { resultFeed } from './testing-results.mjs';
import { testFilter } from './testing-filter.mjs';
import { groupResults, testView, topOf } from './testing-view.mjs';
import { testMenus } from './testing-menus.mjs';
import { continuousTesting } from './continuous-testing.mjs';
import { testingProfiles, byDefault } from './testing-profiles.mjs';
import { testCommands, targetsOf, testsIn } from './test-commands.mjs';
import { outermost, testsAt } from './tests-here.mjs';
import { testMarks } from './test-marks.mjs';
import { keptResults } from './testing-kept.mjs';
import { iconText } from './item-icons.mjs';
import { fileKey, resourceOf } from './texts.mjs';
import { say } from './words.mjs';
import { randomUUID } from 'node:crypto';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { WellDefinedPrefixTree } from 'vs/base/common/prefixTree.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { collectTestStateCounts } from 'vs/workbench/contrib/testing/common/testingProgressMessages.js';
import { TestResultItemChangeReason as Reason } from 'vs/workbench/contrib/testing/common/testResult.js';
import { isStateWithResult } from 'vs/workbench/contrib/testing/common/testingStates.js';
import { TestResultState as State, TestDiffOpType as Op, TestItemExpandState as Expand, TestRunProfileBitset as Group,
  TestControllerCapability as Can,
  testResultStateToContextValues } from 'vs/workbench/contrib/testing/common/testTypes.js';

const text = value => typeof value === 'string' ? value : value?.value ?? '';
const under = (root, id) => root === id || TestId.isChild(root, id);

export function createTesting({ ext, activate, send, dispatch, request, menus, places, storage, execute, choose, openTexts, files, setting, saveAll, showPlaces }) {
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
  // The last test to follow, and searches for tests that go on.
  let following;
  const refreshing = new Set();
  const view = testView({ storage, changed() { tell(); changed(); } });
  // What conditions ask about the extensions with tests.
  const offers = what => [...controllers.values()].some(({ capabilities }) => capabilities & what);
  function tell() {
    for (const [key, value] of Object.entries(view.contexts)) menus.setContext(key, value);
    menus.setContext('testing.providerCount', controllers.size);
    menus.setContext('testing.canRefresh', offers(Can.Refresh));
    menus.setContext('testing.canGoToRelatedCode', offers(Can.CodeRelatedToTest));
    menus.setContext('testing.canGoToRelatedTest', offers(Can.TestRelatedToCode));
    menus.setContext('testing.isRefreshing', refreshing.size > 0);
  }
  // The tests of a place in the code, as an extension knows them.
  async function testsFor(uri, lineNumber, column) {
    const ids = await api.$getTestsRelatedToCode(uri, { lineNumber, column }, CancellationToken.None);
    return ids.flatMap(id => nodes.get(id)?.item ?? []);
  }
  async function showRelated({ file, line, column, code, peek }) {
    const uri = resourceOf(file), found = [];
    if (code) {
      const tests = testsAt(await testsIn(uri, api, nodes), line, column);
      const places = tests.map(({ extId }) => api.$getCodeRelatedToTest(extId, CancellationToken.None));
      found.push(...(await Promise.all(places)).flat());
    } else {
      for (const { uri: place, range } of await testsFor(uri, line, column)) {
        if (place) found.push({ uri: place, range: range ?? new Range(1, 1, 1, 1) });
      }
    }
    const none = code ? say('No related code found.') : say('No related tests found.');
    const several = setting('editor.gotoLocation.multipleTests') ?? 'peek';
    await showPlaces([uri, { lineNumber: line, column }, found, several, none, peek], code ? 'code' : 'tests');
  }
  const history = testHistory({ api, dispatch, request, changed });
  const editor = editorCoverage({ api, send, controllers, history });
  const continuous = continuousTesting({ api, controllers, nodes, request, changed, dispatch,
    tell(text) { report(text, 'error'); }, hidden: () => view.hidden });
  const filter = testFilter();
  let shownStates = new Map();
  const rowMenus = testMenus({ places, controllers, nodes, watch: id => history.selected ? undefined : continuous.state(id), hides: id => view.hidden.has(id),
    tree: () => ({ nodes: history.selected?.nodes ?? nodes, states: shownStates, results: history.selected?.states ?? results }) });
  const marks = testMarks({ api, nodes, controllers, menu: rowMenus.gutter, open: openTexts, send, dispatch, choose, execute, action });
  const feed = resultFeed({ send, menus: rowMenus, runnable: id => ({ run: !!defaultProfiles(id).length, debug: !!defaultProfiles(id, Group.Debug).length }) });
  const kept = keptResults({ storage, results: marks.all });
  const runProfiles = testingProfiles({ api, controllers, storage, dispatch, request, menus,
    changed() { continuous.reconcile(); editor.reconcile(); changed(); } });
  const profilesOf = id => [...controllers.get(id)?.profiles.values() ?? []].sort(byDefault);
  const own = testCommands({ api, files, nodes, execute, request, send, choose,
    profiles: () => [...controllers].map(([controllerId, { label }]) => ({ controllerId, label, profiles: profilesOf(controllerId) })),
    async runTargets(targets, group) {
      history.live();
      if (targets.length) await run({ targets, group });
      else report('No matching test profile found.');
    },
    profilesOf, selected: runProfiles.selected, hides: id => view.hidden.has(id), report,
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

  // Open or close a row, with `all` also the rows inside. Returns whether it
  // is open now.
  function turn({ expanded, nodes }, id, all) {
    const open = !expanded.has(id);
    const parents = new Set([...nodes.keys()].map(TestId.parentId));
    const inside = all ? [...nodes].filter(([key, node]) => TestId.isChild(id, key) && (node.expand || parents.has(key))) : [];
    for (const key of [id, ...inside.map(([key]) => key)]) expanded[open ? 'add' : 'delete'](key);
    return open;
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
    const { children: listed, groups: names } = view.arrange(children);
    const { states, times } = groupResults(listed, visible);
    const away = past ? new Set() : view.hidden;
    const shown = filter.active || away.size ? filter.visible({ nodes: tree, children: listed, states, hidden: away }) : undefined;
    hidden = shown && [...listed].filter(([parent]) => parent === undefined || shown.has(parent))
      .flatMap(([, items]) => items.map(({ extId }) => extId).filter(id => !shown.has(id)));
    const top = topOf(listed);
    if (top.only !== undefined) open.add(top.only);
    if (!past) follow(open, shown);
    const order = view.compare({ states, times });
    shownStates = states;
    rowMenus.begin();
    const items = [];
    function visit(group, depth) {
      if (!group) return;
      group.sort(order);
      for (const item of group) {
        const id = item.extId;
        if (shown && !shown.has(id)) continue;
        const uri = URI.revive(item.uri);
        const expandable = listed.has(id) || (!past && !names.has(id) && nodes.get(id).expand !== Expand.NotExpandable);
        const outdated = !!visible.get(id)?.retired, state = testResultStateToContextValues[states.get(id)];
        const busy = !past && (item.busy || nodes.get(id).expand === Expand.BusyExpanding);
        const { text: label, icons } = iconText(item.label);
        items.push({ id, menu: rowMenus.item(id, item, state, outdated), outdated, busy, watch: past ? undefined : continuous.state(id), label, icons, description: view.isList ? names.get(id) : item.description, depth, expandable, hidden: view.hidden.has(id), other: !past && marks.abilities(item).other,
          expanded: open.has(id), runnable: !past && defaultProfiles(id).length > 0,
          debugs: !past && defaultProfiles(id, Group.Debug).length > 0, covers: !past && defaultProfiles(id, Group.Coverage).length > 0, error: text(item.error),
          refreshes: !past && TestId.isRoot(id) && !!(controllers.get(id)?.capabilities & Can.Refresh),
          path: uri && fileKey(uri),
          line: (item.range?.startLineNumber ?? 1) - 1, column: (item.range?.startColumn ?? 1) - 1,
          state, duration: times.get(id) });
        if (open.has(id)) visit(listed.get(id), depth + 1);
      }
    }
    visit(top.rows, 0);
    const watching = continuous.active;
    const canWatch = continuous.available;
    if (watching !== lastContinuous) menus.setContext('testing.isContinuousModeOn', watching);
    if (canWatch !== lastAvailable) menus.setContext('testing.supportsContinuousRun', canWatch);
    lastContinuous = watching;
    lastAvailable = canWatch;
    rowMenus.flush();
    send({ type: 'testing', snapshot: { items, running: runs.size > 0, watching, canWatch, refreshing: refreshing.size > 0,
      list: view.isList, sorting: view.sorting, hides: view.hidden.size > 0, counts: counts(),
      canRun: runProfiles.selected(Group.Run).length > 0, canDebug: runProfiles.selected(Group.Debug).length > 0,
      canCover: runProfiles.selected(Group.Coverage).length > 0,
      relatesCode: offers(Can.CodeRelatedToTest), relatesTests: offers(Can.TestRelatedToCode),
      historySize: history.size, historical: past && { id: past.id, title: past.title, time: past.time, summary: past.summary } } });
  }

  /** What the number at the icon of the view can be. */
  function counts() {
    const live = [...runs.values()].map(({ result }) => result);
    const { passed = 0, failed = 0, skipped = 0 } = live.length ? collectTestStateCounts(true, live) : history.latest?.counts ?? {};
    return { passed, failed, skipped };
  }

  /** Select the test that runs, or the closest group around it that is open. */
  function follow(open, shown) {
    if (!following) return;
    const { id, always } = following, path = [...TestId.fromString(id).idsFromRoot()].map(String);
    following = undefined;
    const parents = view.isList ? path.slice(0, 1) : path.slice(0, -1);
    if (always) for (const parent of parents) open.add(parent);
    const target = parents.find(parent => !open.has(parent)) ?? id;
    if (nodes.has(target) && shown?.has(target) !== false) queueMicrotask(() => send({ type: 'revealTest', id: target, open: false, focus: false }));
  }

  function remove(root) {
    for (const id of nodes.keys()) if (under(root, id)) {
      nodes.delete(id);
      expanded.delete(id);
      results.delete(id);
    }
  }

  /** Without a controller, nobody needs the results of the last time. */
  let restored = false;
  function restore() {
    if (restored) return;
    restored = true;
    const list = kept.read();
    marks.restore(list);
    history.restore(list);
    feed.restore(list);
  }

  /** What the latest run says about a test. Until a new one says something, the old result stays. */
  function update(id, news, time) {
    const found = news ?? marks.latest(id);
    if (found && nodes.has(id)) results.set(id, { state: found.ownComputedState, duration: found.ownDuration ?? time, retired: !!found.retired });
    else results.delete(id);
  }

  function start(id, options, source) {
    editor.begin(id, options);
    const running = history.begin(id, options, source);
    feed.begin(id, running.result, options);
    marks.began(running.result);
    running.result.onChange(({ item, reason, previousState }) => {
      const state = item.ownComputedState;
      // A fast test ends before anybody has seen it run.
      if (reason === Reason.OwnStateChange && setting('testing.followRunningTest') === true
        && (state === State.Running || (previousState === State.Queued && isStateWithResult(state)))) {
        following = { id: item.item.extId, always: setting('testing.alwaysRevealTestOnStateChange') === true };
      }
      feed.touch(id, item.item.extId);
      if (reason !== Reason.NewMessage) {
        const { extId } = item.item, says = item.ownComputedState !== State.Unset && marks.isNewest(running.result);
        update(extId, says ? item : undefined, results.get(extId)?.duration);
      }
    });
    runs.set(id, running);
    changed();
  }

  const ends = new Set();
  function finish(id) {
    const entry = runs.get(id);
    if (!entry) return;
    runs.delete(id);
    continuous.finished(id);
    history.finish(entry);
    feed.finish(id);
    marks.finished();
    kept.changed();
    editor.finish(id, entry.source?.token.isCancellationRequested);
    changed();
    for (const end of ends) end(id);
  }

  async function run({ targets, exclude = [...view.hidden], group = Group.Run, preserveFocus }, token) {
    const id = randomUUID();
    const source = new CancellationTokenSource(token);
    start(id, { targets, exclude, group }, source);
    try {
      const requests = targets.map(target => ({
        ...target, runId: id, excludeExtIds: exclude.length ? [...nodes.keys()].filter(key => !target.testIds.includes(key)
          && TestId.root(key) === target.controllerId && (exclude.includes(key) || exclude.includes(TestId.localId(key)))) : [],
      }));
      if (preserveFocus !== true && setting('testing.saveBeforeTest') !== false) await saveAll();
      const replies = await api.$runControllerTests(requests, source.token);
      for (const reply of replies) {
        if (reply.error) report(say`An error occurred attempting to run tests: ${reply.error}`, 'error');
      }
      return id;
    } finally {
      finish(id);
      source.dispose();
    }
  }

  // A list has all tests, so it opens all groups. A tree opens those that somebody opens.
  const unfoldRoot = root => api.$expandTest(root, view.isList ? -1 : 0);

  async function discover() {
    await activate('onView:workbench.view.testing');
    opened = true;
    await Promise.all([...controllers.keys()].map(unfoldRoot));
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
    ['testing.cancelRun', 'cancel'], ['testing.refreshTests', 'refresh'], ['testing.cancelTestRefresh', 'cancelRefresh'],
    ['testing.collapseAll', 'collapseAll'], ['testing.unhideAllTests', 'unhideAll'],
    ['testing.configureProfile', 'configureProfile'], ['testing.selectDefaultTestProfiles', 'defaultProfiles'],
    ...[...own.commands.keys()].map(id => [id, id]),
  ]);
  const groups = new Map([['run', Group.Run], ['debug', Group.Debug], ['coverage', Group.Coverage]]);

  async function action({ op, id, args, request: sequence, test, view: opens, beside }) {
    if (op === 'coverageDetails') return editor.load(id, sequence, test, { view: opens === true, beside: beside === true });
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
      for (const id of [...results.keys()]) update(id);
      kept.changed();
      return;
    }
    if (op === 'toggle' && history.selected) {
      turn(history.selected, id, args?.[0]?.all);
      changed();
      return;
    }
    if (op === 'sort') return view.sortBy(args[0]);
    if (op === 'show') {
      view.showAs(args[0]);
      if (opened) await Promise.all([...controllers.keys()].map(unfoldRoot));
      return;
    }
    if (op === 'collapseAll') {
      (history.selected?.expanded ?? expanded).clear();
      return changed();
    }
    if (op === 'hide') return view.hide([id]);
    if (op === 'unhide') return view.unhide([id]);
    if (op === 'unhideAll') return view.unhideAll();
    if (op === 'cancelRefresh') {
      for (const source of refreshing) source.cancel();
      refreshing.clear();
      tell();
      return changed();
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
      const all = args?.[0]?.all;
      if (turn({ expanded, nodes }, id, all)) await api.$expandTest(id, all ? -1 : 0);
    } else if (op === 'refresh') {
      const source = new CancellationTokenSource();
      refreshing.add(source);
      tell();
      changed();
      try { await Promise.all((id ? [id] : [...controllers.keys()]).map(root => api.$refreshTests(root, source.token))); }
      finally {
        refreshing.delete(source);
        source.dispose();
        tell();
      }
    } else if (groups.has(op) && args?.[0]?.file) {
      const { file, line, column, under } = args[0], group = groups.get(op);
      const tests = (await testsIn(resourceOf(file), api, nodes, under))
        .filter(({ extId }) => defaultProfiles(extId, group).length);
      let found = line ? testsAt(tests, line, column) : outermost(tests);
      if (line && !found.length) found = await testsFor(resourceOf(file), line, column);
      const place = under ? 'in the selected file or folder' : line ? 'here' : 'in this file';
      if (!found.length) return report(`No tests found ${place}`);
      history.live();
      await run({ targets: targetsOf(found, group, profilesOf), group });
    } else if (op === 'related' && args?.[0]?.file) {
      await showRelated(args[0]);
    } else if (groups.has(op) && (id || !runs.size)) {
      history.live();
      const targets = [];
      const { visible } = args?.[0] ?? {};
      for (const key of id ? [id] : controllers.keys()) {
        if (!nodes.has(key) || (visible && hidden?.includes(key))) continue;
        for (const { controllerId, profileId } of defaultProfiles(key, groups.get(op))) {
          targets.push({ controllerId, profileId, testIds: [key] });
        }
      }
      const exclude = visible ? hidden ?? [] : undefined;
      if (targets.length) await run({ targets, exclude, group: groups.get(op) });
      else report('No matching test profile found.');
    }
    changed();
  }

  const service = {
    ...runProfiles.service,
    $registerTestController(id, label, capabilities) {
      restore();
      controllers.set(id, { label, capabilities, profiles: new Map() });
      tell();
      expanded.add(id);
      if (opened) dispatch(unfoldRoot(id));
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
      remove(id);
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
        if (op === Op.Add) {
          nodes.set(item.item.extId, item);
          update(item.item.extId);
        }
        if (op === Op.Update) {
          const node = nodes.get(item.extId);
          if (!node) continue;
          node.expand = item.expand ?? node.expand;
          Object.assign(node.item, item.item);
        }
        if (op === Op.Remove) continuous.stop(itemId);
        if (op === Op.Remove) remove(itemId);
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
      for (const id of [...results.keys()]) update(id);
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
      // The view gets a new test with the changes of its controller, if it is really there.
      live.addTestChainToRun(controller, tests.map(deserializeTest));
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
      feed.output(id, task, output.toString(), testId, location);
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
  /** For the debugger: programs of tests belong to their run. */
  const debugged = {
    isLive: id => runs.has(id),
    cancel: id => action({ op: 'cancel', id }),
    onEnd: listener => ends.add(listener),
    async again(id) {
      if (runs.has(id)) {
        const ended = new Promise(resolve => {
          ends.add(function end(run) { if (run === id && ends.delete(end)) resolve(); });
        });
        await debugged.cancel(id);
        await ended;
      }
      return action({ op: 'rerun', id });
    },
  };

  return { service, action, commands, debugged, opened: marks.sync, shutdown() { marks.stop(); kept.stop(); editor.clear(); continuous.stop(); } };
}
