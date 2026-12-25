// Live coverage in the editor is scoped to one completed run. Keep the
// extension's coverage IDs private and resolve just the selected file/task.
import { randomUUID } from 'node:crypto';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { DetailType } from 'vs/workbench/contrib/testing/common/testTypes.js';
import { isAnyFile, keyOf } from './texts.mjs';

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

function place(loc) {
  if (!loc || typeof loc !== 'object') return;
  const range = 'startLineNumber' in loc;
  const start = range ? position(loc.startLineNumber, loc.startColumn) : position(loc.lineNumber, loc.column);
  const end = range ? position(loc.endLineNumber, loc.endColumn) : start;
  if (!start || !end || end.line < start.line || (end.line === start.line && end.character < start.character)) return;
  return { start, end };
}

function sums(value) {
  const covered = hits(value?.covered);
  const total = hits(value?.total);
  if (covered !== undefined && total !== undefined && covered <= total) return { covered, total };
}

function entries(details) {
  if (!Array.isArray(details) || details.length > 50_000) return;
  const result = [];
  let branches = 0;
  for (const detail of details) {
    if (detail?.type !== DetailType.Statement && detail?.type !== DetailType.Declaration) continue;
    const where = place(detail.location);
    const count = hits(detail.count);
    if (!where || count === undefined) continue;
    const declaration = detail.type === DetailType.Declaration;
    const arms = [];
    if (Array.isArray(detail.branches)) {
      branches += detail.branches.length;
      if (branches > 200_000) return;
      for (const branch of detail.branches) {
        const count = hits(branch?.count);
        if (count === undefined) continue;
        // Without a place of its own, a branch belongs to the end.
        const own = place(branch.location);
        arms.push({ ...own ?? { start: where.end, end: where.end, point: true }, count });
      }
    }
    result.push({ ...where, count, declaration, missedBranches: arms.filter(arm => !arm.count).length, arms,
      ...declaration && { name: String(detail.name ?? '').slice(0, 256).replace(/[\x00-\x1f]/g, ' ').toWellFormed() } });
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
  // The active editor waits for one file. Each file that is open in the view
  // or in another editor waits on its own.
  const pending = new Map();
  function cancel(slot = '') {
    const previous = pending.get(slot);
    pending.delete(slot);
    previous?.source.dispose(true);
    clearTimeout(previous?.timer);
  }
  function hide() {
    for (const slot of [...pending.keys()]) cancel(slot);
    if (run?.shown) send({ type: 'testCoverage', files: [] });
    if (run) run.shown = false;
  }
  function clear() {
    hide();
    run = undefined;
  }
  function show() {
    reconcile();
    if (!run?.published || run.shown) return Boolean(run?.shown);
    run.shown = true;
    send({ type: 'testCoverage', files: run.published.files, tests: run.published.tests });
    return true;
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
    const isThere = uri?.scheme === 'vscode-remote';
    if (!(isThere || (uri?.scheme === 'file' && !uri.authority)) || uri.query || uri.fragment) return;
    const path = keyOf(uri);
    const statements = sums(coverage.statement);
    if (!isAnyFile(path) || /[\x00-\x1f]/.test(uri.path) || path.length > 4096 || !statements) return;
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
      ...statements, branches: sums(coverage.branch), functions: sums(coverage.declaration),
    } });
    return true;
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
    run.published = { files, tests };
    run.testIds = ids;
    show();
  }
  async function load(id, request, test, { view = false, beside = false } = {}) {
    reconcile();
    const file = run?.shown && run.files.get(id);
    if (!file || !Number.isSafeInteger(request) || request < 0) return;
    if (test != null && !file.included.has(test)) return;
    const testId = test == null ? undefined : run.testIds[test];
    const slot = view ? id : beside ? `beside ${id}` : '';
    cancel(slot);
    const source = new CancellationTokenSource();
    const current = { source };
    pending.set(slot, current);
    const reply = (items, error) => {
      if (pending.get(slot) !== current) return;
      pending.delete(slot);
      clearTimeout(current.timer);
      source.dispose(Boolean(error));
      send({ type: 'testCoverageDetails', id, request, test, view, beside, entries: items ?? [], error });
    };
    current.timer = setTimeout(() => reply(undefined, 'Coverage provider timed out.'), 30000);
    try {
      const details = await api.$getCoverageDetails(file.coverageId, testId, source.token);
      if (pending.get(slot) !== current) return;
      const items = entries(details ?? []);
      reply(items, items ? undefined : 'Coverage details exceed the editor limit.');
    } catch {
      reply(undefined, 'The extension could not load coverage for this file.');
    }
  }
  return { begin, report, finish, reconcile, load, cancel, clear, hide, show };
}
