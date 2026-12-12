import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { plan, taskFolder } from './configuration.mjs';
import { run, stop } from './runner.mjs';

export function matchTask(tasks, ref, phase) {
  let found;
  if (phase && ref === '${defaultBuildTask}') {
    found = tasks.filter(t => t.group?._id === 'build' && t.group.isDefault === true);
  } else if (typeof ref === 'string' && ref.trim()) {
    found = tasks.filter(t => t.name === ref);
    if (!found.length) found = tasks.filter(t => t.source.label + ': ' + t.name === ref);
  } else if (ref && typeof ref.type === 'string') {
    found = tasks.filter(t => Object.entries(ref).every(([key, value]) => isDeepStrictEqual(t.definition[key], value)));
  } else throw new Error('Expected a task label or task definition in ' +
    (phase ?? 'dependsOn'));
  if (found.length !== 1) {
    throw new Error((found.length ? 'Ambiguous' : 'Unknown') + ' ' + (phase ?? 'task dependency') + ' ' + JSON.stringify(ref));
  }
  return found[0];
}

// Validate and expand the complete graph before requesting any approvals.
// A shared vertex appears in the review list once, in dependency-first order.
export function prepareGroup(root, catalog, workspace, file, fingerprint) {
  const visiting = new Set(), jobs = new Map(), reviews = [];
  function visit(task) {
    if (visiting.has(task)) throw new Error('Circular task dependency at ' + task.name);
    if (jobs.has(task)) return jobs.get(task);
    if (jobs.size >= 64) throw new Error('Task graph exceeds 64 tasks');
    if (task.dependencies?.length > 64) throw new Error('Task exceeds 64 direct dependencies');
    if (task !== root && task.isBackground) throw new Error('Background task dependencies require a readiness matcher');
    if (task.dependencies && !['sequence', 'parallel'].includes(task.order)) {
      throw new Error('Invalid dependsOrder on ' + task.name);
    }
    const prepared = task.compound ? undefined : plan(task, workspace, file);
    // CustomExecution callbacks are stored upstream under the $createTaskId key.
    const id = prepared?.custom ? (task._id ?? fingerprint(task)) : randomUUID();
    const job = { execution: { id, task }, plan: prepared };
    jobs.set(task, job);
    visiting.add(task);
    // A sibling folder can contain a task with exactly the same label or
    // definition. Resolve dependsOn within its declaring configuration.
    let candidates = catalog;
    if (task.dependencies && (workspace.configuration || workspace.folders.length > 1)) {
      const folder = taskFolder(task, workspace);
      candidates = catalog.filter(t => folder ? taskFolder(t, workspace) === folder : t.source.scope === task.source.scope);
    }
    job.children = [...new Set((task.dependencies ?? []).map(ref => visit(matchTask(candidates, ref))))];
    visiting.delete(task);
    if (prepared) reviews.push(job);
    return job;
  }
  const job = visit(root);
  const ids = new Set([...jobs.values()].map(j => j.execution.id));
  return { root: job, execution: job.execution, reviews, ids, active: new Set(), consent: new CancellationTokenSource() };
}

async function halt(group, force) {
  await Promise.all([...group.active].map(job => stop(job, force)));
}

export async function stopGroup(group, force = false) {
  if (!group) return;
  group.cancelled = true;
  group.consent.cancel();
  await halt(group, force);
}

// The native panel shows one run and a combined log. Each executable still
// receives its own task/process events through the upstream extension API.
export async function runGroup(group, api, emit, terminals) {
  const { root, active } = group;
  if (group.cancelled) {
    emit({ op: 'ended', cancelled: true });
    return api.$OnDidEndTask(root.execution);
  }
  if (!root.children.length) {
    active.add(root);
    return run(root, api, emit, terminals);
  }
  const busy = new Map();
  let failed;
  emit({ op: 'started', name: root.execution.task.name });
  const skipped = () => group.cancelled || !!failed;
  const log = text => emit({ op: 'output', text });

  async function fail(job, reason, code) {
    if (skipped()) return;
    failed = { code, error: job.execution.task.name + ' failed. ' + reason };
    await halt(group, false);
  }
  function start(job) {
    if (!busy.has(job)) busy.set(job, perform(job));
    return busy.get(job);
  }
  async function perform(job) {
    const { execution, children } = job;
    const { id, task } = execution;
    if (skipped()) return;
    try {
      if (!job.plan) {
        await api.$onWillStartTask(id);
        await api.$onDidStartTask(execution, -1, task.definition);
      }
      if (task.order === 'sequence') {
        for (const child of children) {
          await start(child);
          if (skipped()) return;
        }
      } else await Promise.all(children.map(start));
      if (skipped() || !job.plan) return;
      active.add(job);
      job.started = true;
      let end;
      await run(job, api, event => {
        if (event.op === 'started') log('\n▶ ' + task.name + '\n');
        else if (event.op === 'output') emit(event);
        else end = event;
      }, terminals);
      if (end.error || end.cancelled || (end.code != null && end.code !== 0)) {
        await fail(job, end.error ?? 'Exit code ' + end.code, end.code);
      }
    } catch (error) {
      await fail(job, error.message);
    } finally {
      active.delete(job);
      // executeTask may already hold the root execution when a dependency
      // fails before its own command can launch. Release that handle too.
      if (!job.plan || (job === root && !job.started)) {
        try { await api.$OnDidEndTask(execution); }
        catch (error) { await fail(job, error.message); }
      }
    }
  }
  try {
    await start(root);
  } finally {
    emit({ op: 'ended', code: 0, ...failed, cancelled: !!group.cancelled });
  }
}
