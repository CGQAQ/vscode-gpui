// Live coverage in the editor is scoped to one completed run. Keep the
// extension's coverage IDs private and resolve just the selected file/task.
import { randomUUID } from 'node:crypto';
import { isAbsolute } from 'node:path';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { DetailType } from 'vs/workbench/contrib/testing/common/testTypes.js';

function hits(count) {
  if (typeof count === 'boolean') return Number(count);
  if (Number.isSafeInteger(count) && count >= 0) return count;
}

function position(line, column) {
  if (Number.isSafeInteger(line) && line > 0 && line <= 0x7fffffff
      && Number.isSafeInteger(column) && column > 0 && column <= 0x7fffffff) {
    return { line: line - 1, character: column - 1 };
  }
}

function entries(details) {
  if (!Array.isArray(details) || details.length > 50_000) return;
  const result = [];
  let branches = 0;
  for (const detail of details) {
    if (detail?.type !== DetailType.Statement && detail?.type !== DetailType.Declaration) continue;
    const loc = detail.location;
    const count = hits(detail.count);
    if (!loc || typeof loc !== 'object' || count === undefined) continue;
    const range = 'startLineNumber' in loc;
    const start = range ? position(loc.startLineNumber, loc.startColumn) : position(loc.lineNumber, loc.column);
    const end = range ? position(loc.endLineNumber, loc.endColumn) : start;
    if (!start || !end || end.line < start.line || (end.line === start.line && end.character < start.character)) continue;
    let missedBranches = 0;
    if (Array.isArray(detail.branches)) {
      branches += detail.branches.length;
      if (branches > 200_000) return;
      for (const branch of detail.branches) if (hits(branch?.count) === 0) missedBranches++;
    }
    result.push({ start, end, count, declaration: detail.type === DetailType.Declaration, missedBranches });
  }
  return result;
}

// TestIds refer to the completed run (including its original hierarchy).
// Keep them out of the UI and use small per-run indices on the wire.
function testIndex(result) {
  const indices = new Map();
  const tests = [];
  const ids = [];
  let bytes = 0;
  const labelOf = id => result.nodes.get(id)?.item.label?.slice(0, 128)
    .replace(/[\x00-\x1f]/g, ' ').trim().toWellFormed();
  function index(id) {
    if (indices.has(id)) return indices.get(id);
    const label = labelOf(id);
    if (!label || tests.length >= 8192 || bytes >= 512_000) return;
    const parents = [];
    let parent = TestId.parentId(id);
    for (let depth = 0; parent && depth < 8; depth++) {
      const name = labelOf(parent);
      if (name) parents.unshift(name);
      parent = TestId.parentId(parent);
    }
    const description = parents.join(' › ').slice(-192).toWellFormed();
    bytes += label.length + description.length;
    const key = tests.length;
    indices.set(id, key);
    ids.push(id);
    tests.push({ label, description });
    return key;
  }
  return { tests, ids, index };
}

export function editorCoverage({ api, send, controllers, history }) {
  let run;
  let pending;
  function cancel() {
    const previous = pending;
    pending = undefined;
    previous?.source.dispose(true);
    clearTimeout(previous?.timer);
  }
  function clear() {
    cancel();
    const visible = run?.published;
    run = undefined;
    if (visible) send({ type: 'testCoverage', files: [] });
  }
  function begin(id, options) {
    clear();
    if (options.continuous || options.persist === false) return;
    const owners = options.targets.map(({ controllerId, profileId }) => {
      const controller = controllers.get(controllerId);
      return { controllerId, profileId, controller, profile: controller?.profiles.get(profileId) };
    });
    run = { id, owners, reports: new Map(), files: new Map(), bytes: 0, links: 0, linkBytes: 0 };
  }
  function reconcile() {
    if (run?.owners.some(({ controllerId, profileId, controller, profile }) =>
      !controller || controllers.get(controllerId) !== controller ||
      (profileId !== undefined && (!profile || controller.profiles.get(profileId) !== profile)))) clear();
  }
  function report(id, task, coverage, name) {
    if (run?.id !== id || run.published) return;
    const uri = URI.revive(coverage.uri);
    if (uri?.scheme !== 'file' || uri.authority || uri.query || uri.fragment) return;
    const path = uri.fsPath;
    const { covered, total } = coverage.statement ?? {};
    if (!isAbsolute(path) || /[\x00-\x1f]/.test(path) || path.length > 4096 ||
        hits(covered) === undefined || hits(total) === undefined || covered > total) return;
    const key = JSON.stringify([task, path]);
    const previous = run.reports.get(key);
    if (!previous && (run.reports.size >= 4096 || run.bytes + path.length > 512_000)) return;
    if (!previous) run.bytes += path.length;
    // On duplicate reports only the final set of included tests applies.
    // Preserve file totals even when a provider exceeds the filter budget.
    run.links -= previous?.testIds.size ?? 0;
    run.linkBytes -= previous?.linkBytes ?? 0;
    const testIds = new Set();
    let linkBytes = 0;
    if (Array.isArray(coverage.testIds)) {
      for (const id of coverage.testIds.slice(0, 8192)) {
        if (run.links + testIds.size >= 100_000) break;
        if (typeof id !== 'string' || id.length > 4096 || testIds.has(id)) continue;
        if (run.linkBytes + linkBytes + id.length > 4_000_000) break;
        testIds.add(id);
        linkBytes += id.length;
      }
    }
    run.links += testIds.size;
    run.linkBytes += linkBytes;
    run.reports.set(key, { coverageId: coverage.id, testIds, linkBytes, file: {
      id: randomUUID(), path, task: String(name ?? '').slice(0, 128).toWellFormed(),
      covered: Number(covered), total: Number(total),
    } });
  }
  function finish(id, cancelled) {
    reconcile();
    if (run?.id !== id) return;
    const result = history.byId(id);
    if (cancelled || !result || !run.reports.size) return clear();
    const files = [];
    const { index, tests, ids } = testIndex(result);
    for (const { coverageId, testIds, file } of run.reports.values()) {
      const included = [...testIds].map(index).filter(Number.isInteger);
      run.files.set(file.id, { coverageId, included: new Set(included) });
      files.push({ ...file, tests: included });
    }
    run.reports.clear();
    run.published = true;
    run.testIds = ids;
    send({ type: 'testCoverage', files, tests });
  }
  async function load(id, request, test) {
    reconcile();
    const file = run?.files.get(id);
    if (!file || !Number.isSafeInteger(request) || request < 0) return;
    if (test != null && !file.included.has(test)) return;
    const testId = test == null ? undefined : run.testIds[test];
    cancel();
    const source = new CancellationTokenSource();
    const current = pending = { source };
    const reply = (items, error) => {
      if (pending !== current) return;
      pending = undefined;
      clearTimeout(current.timer);
      source.dispose(Boolean(error));
      send({ type: 'testCoverageDetails', id, request, test, entries: items ?? [], error });
    };
    current.timer = setTimeout(() => reply(undefined, 'Coverage provider timed out.'), 30000);
    try {
      const details = await api.$getCoverageDetails(file.coverageId, testId, source.token);
      if (pending !== current) return;
      const items = entries(details ?? []);
      reply(items, items ? undefined : 'Coverage details exceed the editor limit.');
    } catch {
      reply(undefined, 'The extension could not load coverage for this file.');
    }
  }
  return { begin, report, finish, reconcile, load, cancel, clear };
}
