import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { say } from '../words.mjs';
import { plan, taskFolder } from './configuration.mjs';
import { place } from './customize.mjs';
import { reserve, run, stop } from './runner.mjs';
import { firstFolder, isMulti } from '../workspace.mjs';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';

/**
 * Finds a task by its name or by its definition. A task of the user can have
 * the name of one in the workspace. Each finds the ones beside it first, and
 * everything else means the workspace. A file comes before the extensions.
 */
export function matchTask(tasks, ref, from) {
  let found = [];
  if (typeof ref === 'string') {
    found = tasks.filter(t => t.name === ref);
    if (!found.length) found = tasks.filter(t => t.source.label + ': ' + t.name === ref);
  } else if (typeof ref?.type === 'string') {
    found = tasks.filter(t => Object.entries(ref).every(([key, value]) => isDeepStrictEqual(t.definition[key], value)));
  }
  const own = task => task?.source.scope === TaskScope.Global;
  const near = found.filter(task => own(task) === own(from));
  if (near.length) found = near;
  return found.find(task => task[place]) ?? found.at(-1);
}

/** As in VS Code, a task has the icon and the color of the one that needs it, if it has none. */
const mixed = (own, other) => own || other ? { id: own?.id || other?.id, color: own?.color || other?.color } : undefined;

// Validate and expand the complete graph before requesting any approvals.
// A shared vertex appears in the review list once, in dependency-first order.
// `tell` hears of what is missing. The rest of the graph can still run.
export function prepareGroup(root, catalog, workspace, fingerprint, phase, tell) {
  const visiting = new Set(), jobs = new Map(), ordered = [];
  function visit(task, parent) {
    if (visiting.has(task)) {
      const text = say`There is a dependency cycle. See task "${task.name}".`;
      tell(text);
      return { failure: text, children: [] };
    }
    if (jobs.has(task)) return jobs.get(task);
    if (jobs.size >= 64) throw new Error('Task graph exceeds 64 tasks');
    if (task.dependencies?.length > 64) throw new Error('Task exceeds 64 direct dependencies');
    // Each TaskExecution (and therefore each terminate handle) is unique.
    // CustomExecution discovery still uses the provider's stable callback key.
    const callback = task.execution?.customExecution ? (task._id ?? fingerprint(task)) : undefined;
    const job = { execution: { id: randomUUID(), task }, callback, icon: mixed(task.icon, parent?.icon) };
    jobs.set(task, job);
    visiting.add(task);
    // A sibling folder can contain a task with exactly the same label or
    // definition. Resolve dependsOn within its declaring configuration.
    const folder = taskFolder(task, workspace);
    let candidates = catalog;
    if (task.dependencies && isMulti(workspace)) {
      candidates = catalog.filter(t => folder ? taskFolder(t, workspace) === folder : t.source.scope === task.source.scope);
    }
    const children = (task.dependencies ?? []).flatMap(ref => {
      const found = matchTask(candidates, ref, task);
      if (found) return visit(found, job);
      const at = folder?.uri ?? workspace.configuration ?? firstFolder(workspace);
      tell(say`Couldn't resolve dependent task '${typeof ref === 'string' ? ref : JSON.stringify(ref)}' in workspace folder '${at}'`);
      return [];
    });
    job.children = [...new Set(children)];
    visiting.delete(task);
    ordered.push(job);
    return job;
  }
  const job = visit(root);
  const ids = new Set(ordered.map(j => j.execution.id));
  return { root: job, run: job.execution.id, execution: job.execution, ordered, ids, phase, active: new Set(),
    consent: new CancellationTokenSource(), stopped: Promise.withResolvers() };
}

/** Takes what already runs as it is. Only the rest of the graph is left to start. */
export function share(group, running) {
  const own = new Set();
  function visit(job) {
    if (own.has(job)) return;
    own.add(job);
    for (const child of job.children) {
      if (child.failure) continue;
      child.other = running(child.execution.task);
      if (!child.other) visit(child);
    }
  }
  visit(group.root);
  group.ordered = group.ordered.filter(job => own.has(job));
  group.ids = new Set(group.ordered.map(job => job.execution.id));
}

// Resolve the complete graph once, before the first task review.
export async function preparePlans(group, workspace, file, matchers, inputs, systems, shell, computer) {
  group.reviews = [];
  for (const job of group.ordered) {
    const { task } = job.execution;
    matchers.showIssues(task);
    if (!task.compound) {
      job.plan = job.earlier ?? plan(task, workspace, file, inputs.values(task), shell, inputs.shown(task), computer);
      if (task.execution?.process != null) {
        const { executable, shown } = job.plan;
        await systems.resolveExecutable(taskFolder(task, workspace)?.uri ?? firstFolder(workspace), job.plan);
        if (group.cancelled) return;
        if (shown?.executable === executable) shown.executable = job.plan.executable;
      }
      job.matcher = matchers(task, job.plan.cwd);
      group.reviews.push(job);
    }
  }
}

export async function stopGroup(group, force = false) {
  if (!group) return;
  group.cancelled = true;
  group.consent?.cancel();
  group.stopped.resolve({ cancelled: true });
  await Promise.all([...group.active].map(job => stop(job, force)));
}

/** Stops one task. What it needed before goes on. If it still waits for others, they stop. */
export async function end(group, job = group.root) {
  if (group.active.has(job)) return stop(job);
  if (job === group.root) return stopGroup(group);
  job.cancelled = true;
}

/** What waits for a task that watches files hears of it at the end of each round. */
function watching(job) {
  function tell(state) {
    job.state = state;
    for (const resolve of job.waits ?? []) resolve(state);
    job.waits = undefined;
  }
  return {
    busy() { if (!job.state?.error) job.state = undefined; },
    // The last output can come after a failed end, which counts more.
    ready(errors) { if (!job.cancelled && !job.exitFailed) tell({ isReady: true, errors }); },
    failure: error => tell({ error }),
  };
}

/** When a task has done what others wait for: at its end, or once it watches files and waits for the next change. */
export function settled(job) {
  if (!job.matcher?.watching) return job.outcome;
  if (job.state) return Promise.resolve(job.state);
  const { promise, resolve } = Promise.withResolvers();
  (job.waits ??= new Set()).add(resolve);
  return Promise.race([promise, job.outcome]);
}

const ready = task => '\n✓ ' + task.name + ' ready. Watching for changes.\n';

export const isFine = ({ code, error, cancelled, isReady }) => !!isReady || !code && !error && !cancelled;

/**
 * Runs a task after the ones that it needs. Each executable receives its own
 * events through the upstream extension API, and the panel has one log for all.
 * `running` finds what somebody else has started. A task that goes on after
 * the one that needed it goes to `split`.
 */
export async function runGroup(group, { api, emit, terminals, tell, running, split }) {
  const { root, active } = group, isAlone = !root.children.length, started = new Map();
  if (group.cancelled) {
    root.outcome = Promise.resolve({ cancelled: true });
    root.isDone = true;
    emit({ op: 'ended', cancelled: true });
    return api.$OnDidEndTask(root.execution);
  }
  for (const job of group.ordered) job.emit = emit;
  const log = text => emit({ op: 'output', text });

  function need(child, parent) {
    if (child.failure) return Promise.resolve({ error: child.failure, isTold: true });
    if (!started.has(child)) started.set(child, begin(child, parent));
    return started.get(child);
  }
  async function begin(child, parent) {
    const { task } = child.execution, other = child.other ?? running(task);
    if (!other) {
      tell(parent, 'dependsOnStarted');
      perform(child);
    }
    const result = await (other ? Promise.race([settled(other), group.stopped.promise]) : settled(child));
    if (result.isReady) log(ready(task));
    if (isFine(result) || result.isTold || result.cancelled) return result;
    const error = task.name + ' failed. ' + (result.error ?? 'Exit code ' + result.code);
    log('\n✗ ' + error + '\n');
    return { ...result, error, isTold: true };
  }
  function perform(job) {
    if (job.matcher?.watching) job.watch = watching(job);
    job.outcome = work(job).catch(error => ({ error: error.message })).then(result => {
      job.isDone = true;
      return result;
    });
    return job.outcome;
  }
  async function work(job) {
    const { execution, children } = job, { task } = execution, needs = [];
    let hasRun = false;
    try {
      await reserve(job, api);
      if (!job.plan) await api.$onDidStartTask(execution, -1, task.definition);
      for (const child of children) {
        if (group.cancelled || job.cancelled) break;
        needs.push(need(child, job));
        if (task.order === 'sequence' && !isFine(await needs.at(-1))) break;
      }
      // One that failed doesn't stop the others. As in VS Code, they come to their end first.
      const bad = (await Promise.all(needs)).find(result => !isFine(result));
      if (group.cancelled || job.cancelled) return { cancelled: true };
      if (bad) return bad;
      if (!job.plan) {
        for (const kind of ['acquiredInput', 'end']) tell(job, kind);
        return { code: 0 };
      }
      active.add(job);
      hasRun = true;
      let end;
      await run(job, api, event => {
        if (event.op === 'ended') end = event;
        else if (event.op === 'output') job.emit(event);
        else if (!isAlone) log('\n▶ ' + task.name + '\n');
      }, terminals, tell);
      const { code, error, cancelled } = end;
      return { code, error, cancelled };
    } finally {
      active.delete(job);
      // A dependency can fail before the command itself launches. Release
      // what waits for it too.
      if (!hasRun) await api.$OnDidEndTask(execution);
    }
  }

  emit({ op: 'started', name: root.execution.task.name });
  const outcome = perform(root);
  if (root.matcher?.watching) settled(root).then(({ isReady }) => { if (isReady) log(ready(root.execution.task)); });
  const { code, error, cancelled } = await outcome;
  if (group.cancelled) await Promise.all(group.ordered.map(job => job.outcome));
  else for (const job of active) split(job);
  emit({ op: 'ended', code, error, cancelled: !!(group.cancelled || cancelled) });
}
