// Use Code - OSS's per-task aggregation and serialization for both snapshots
// and the testObserver API. Keep the same 32-run window as ExtHostTesting.
import { stripIcons } from 'vs/base/common/iconLabels.js';
import { URI } from 'vs/base/common/uri.js';
import { NullTelemetryService } from 'vs/platform/telemetry/common/telemetryUtils.js';
import { collectTestStateCounts } from 'vs/workbench/contrib/testing/common/testingProgressMessages.js';
import { LiveTestResult } from 'vs/workbench/contrib/testing/common/testResult.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { ITestItem, ITestMessage, TestResultState as State } from 'vs/workbench/contrib/testing/common/testTypes.js';

const identity = { asCanonicalUri: uri => uri };
export const deserializeTest = item => ITestItem.deserialize(identity, item);
export const deserializeMessage = message => ITestMessage.deserialize(identity, message);

export function testHistory({ api, dispatch, request, changed }) {
  const recent = [];
  let selected;
  let order = 0;

  function begin(id, options, source) {
    const result = new LiveTestResult(id, options.persist !== false, options, ++order, NullTelemetryService);
    return { source, result, coverage: new Map() };
  }

  function drop(entry) {
    if (entry === selected) selected = undefined;
    if (!entry.request.continuous) dispatch(api.$disposeRun(entry.id));
  }

  function remember(result, { tasks, request }, coverage) {
    const nodes = new Map();
    const states = new Map();
    const expanded = new Set();
    for (const { item, ownComputedState, ownDuration } of result.tests) {
      nodes.set(item.extId, { item });
      states.set(item.extId, { state: ownComputedState, duration: ownDuration });
      const parent = TestId.parentId(item.extId);
      if (parent) expanded.add(parent);
    }
    const counts = result.counts;
    const summary = [counts[State.Passed] + ' passed',
      (counts[State.Failed] + counts[State.Errored]) + ' failed', counts[State.Skipped] + ' skipped'].join(', ');
    const title = tasks.map(t => t.name).filter(Boolean).join(', ')
      || request.targets.flatMap(t => t.testIds).map(id => nodes.get(id)?.item.label).filter(Boolean).map(label => stripIcons(label).trim()).join(', ')
      || 'Test Run';
    recent.unshift({ id: result.id, title, summary, counts: collectTestStateCounts(false, [result]), time: new Date(result.completedAt).toLocaleString(),
      nodes, states, expanded, request: result.request, coverage: tasks.map(t => coverage.get(t.id)) });
    if (recent.length > 32) drop(recent.pop());
  }

  /** Results of an earlier window, the latest one first. */
  function restore(results) {
    if (!results.length) return;
    dispatch(api.$publishTestResults(results.map(result => result.toJSONWithMessages())));
    for (const result of [...results].reverse()) remember(result, result.toJSON(), new Map());
  }

  function finish({ result, coverage }) {
    result.markComplete();
    const serialized = result.toJSONWithMessages();
    try {
      if (!serialized) return;
      for (const task of serialized.tasks) task.hasCoverage = coverage.has(task.id);
      dispatch(api.$publishTestResults([serialized]));
      remember(result, serialized, coverage);
    } finally {
      result.dispose();
      // A continuous provider may reuse its request object on the next edit.
      // Release its ended tracker so createTestRun creates a fresh run ID.
      if (!serialized || result.request.continuous) dispatch(api.$disposeRun(result.id));
    }
  }

  async function pick() {
    const choices = [...recent];
    if (!choices.length) return;
    const items = choices.map((r, handle) => ({ handle, label: r.title, description: r.time, detail: r.summary }));
    const { ok, value } = await request({ type: 'pick', title: 'Test Run History', items });
    if (!ok || !recent.includes(choices[value])) return;
    selected = choices[value];
    changed();
  }

  function clear() {
    for (const entry of recent.splice(0)) drop(entry);
    changed();
  }

  async function details(id, index, uri, token) {
    const entry = recent.find(r => r.id === id);
    const coverageId = entry?.coverage[index]?.get(URI.revive(uri).toString());
    if (!coverageId || entry.request.continuous) return [];
    return await api.$getCoverageDetails(coverageId, undefined, token) ?? [];
  }

  return {
    begin, finish, restore, pick, clear, details,
    get size() { return recent.length; },
    get selected() { return selected; },
    get latest() { return recent[0]; },
    byId(id) { return recent.find(r => r.id === id); },
    live() { selected = undefined; changed(); },
  };
}
