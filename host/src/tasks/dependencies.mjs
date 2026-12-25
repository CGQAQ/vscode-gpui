import { randomUUID } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { plan, taskFolder } from './configuration.mjs';
import { reserve, run, stop } from './runner.mjs';
import { firstFolder } from '../workspace.mjs';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';

// A task of the user can have the name of one in the workspace. Each finds
// the ones beside it first, and everything else means the workspace.
export function matchTask(tasks, ref, phase, from) {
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
  if (found.length > 1) {
    const own = task => task?.source.scope === TaskScope.Global;
    const near = found.filter(task => own(task) === own(from));
    if (near.length) found = near;
  }
  if (found.length !== 1) {
    throw new Error((found.length ? 'Ambiguous' : 'Unknown') + ' ' + (phase ?? 'task dependency') + ' ' + JSON.stringify(ref));
  }
  return found[0];
}

// Validate and expand the complete graph before requesting any approvals.
// A shared vertex appears in the review list once, in dependency-first order.
export function prepareGroup(root, catalog, workspace, fingerprint, phase) {
  const visiting = new Set(), jobs = new Map(), ordered = [];
  function visit(task) {
    if (visiting.has(task)) throw new Error('Circular task dependency at ' + task.name);
    if (jobs.has(task)) return jobs.get(task);
    if (jobs.size >= 64) throw new Error('Task graph exceeds 64 tasks');
    if (task.dependencies?.length > 64) throw new Error('Task exceeds 64 direct dependencies');
    if (task.dependencies && !['sequence', 'parallel'].includes(task.order)) {
      throw new Error('Invalid dependsOrder on ' + task.name);
    }
    // Each TaskExecution (and therefore each terminate handle) is unique.
    // CustomExecution discovery still uses the provider's stable callback key.
    const callback = task.execution?.customExecution ? (task._id ?? fingerprint(task)) : undefined;
    const job = { execution: { id: randomUUID(), task }, callback };
    jobs.set(task, job);
    visiting.add(task);
    // A sibling folder can contain a task with exactly the same label or
    // definition. Resolve dependsOn within its declaring configuration.
    let candidates = catalog;
    if (task.dependencies && (workspace.configuration || workspace.folders.length > 1)) {
      const folder = taskFolder(task, workspace);
      candidates = catalog.filter(t => folder ? taskFolder(t, workspace) === folder : t.source.scope === task.source.scope);
    }
    job.children = [...new Set((task.dependencies ?? []).map(ref => visit(matchTask(candidates, ref, undefined, task))))];
    visiting.delete(task);
    ordered.push(job);
    return job;
  }
  const job = visit(root);
  const ids = new Set(ordered.map(j => j.execution.id));
  return { root: job, run: job.execution.id, execution: job.execution, ordered, ids, phase, active: new Set(), consent: new CancellationTokenSource() };
}

// Resolve the complete graph once, before the first task review.
export async function preparePlans(group, workspace, file, matchers, inputs, systems, shell, computer) {
  const { phase } = group;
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
    if (task.isBackground && !job.matcher?.watching && (phase || job !== group.root)) {
      throw new Error((phase ?? 'Task dependency') + ' requires a foreground task or a background task with a readiness matcher');
    }
    if (phase === 'preLaunchTask' && job.matcher?.watching) group.session ??= Promise.withResolvers();
  }
}

async function halt(group, force) {
  await Promise.all([...group.active].map(job => stop(job, force)));
}

// Watchers belong to the task graph that approved them. Stopping them once
// the consumer finishes is a normal completion, distinct from a user Stop.
export async function finishWatchers(group) {
  group.finishing = true;
  await halt(group, false);
}

export async function stopGroup(group, force = false) {
  if (!group) return;
  group.cancelled = true;
  group.consent.cancel();
  await halt(group, force);
}

// Each graph has one combined log in the native panel. Each executable still
// receives its own task/process events through the upstream extension API.
export async function runGroup(group, api, emit, terminals, tell = () => {}) {
  const { root, active } = group;
  if (group.cancelled) {
    emit({ op: 'ended', cancelled: true });
    return api.$OnDidEndTask(root.execution);
  }
  if (!root.children.length && !root.matcher?.watching) {
    active.add(root);
    return run(root, api, emit, terminals, tell);
  }
  const busy = new Map(), watchers = [];
  let failed;
  emit({ op: 'started', name: root.execution.task.name });
  const skipped = () => group.cancelled || group.finishing || !!failed;
  const log = text => emit({ op: 'output', text });

  async function fail(job, reason, code) {
    if (skipped()) return;
    failed = { code, error: job.execution.task.name + ' failed. ' + reason };
    await halt(group, false);
  }
  function start(job) {
    if (busy.has(job)) return busy.get(job);
    if (!job.matcher?.watching) {
      busy.set(job, perform(job));
    } else {
      // A dependency awaits the first completed build. Keep the actual
      // process live and cancellable until its consumer has finished.
      const signal = Promise.withResolvers();
      job.watch = {
        ready(errors) {
          // Final output can be flushed after a failed process has exited.
          // In that case let perform() propagate the exit failure first.
          if (job.cancelled || job.exitFailed) return;
          // The user can start debugging in spite of errors in the task itself.
          const asks = group.phase === 'preLaunchTask' && job === root;
          if (asks) job.readyErrors = !!errors;
          const required = !asks && (group.phase || job !== root);
          signal.resolve(required && errors ? 'Errors reported by a problem matcher.' : undefined);
        },
        failure: signal.resolve,
      };
      watchers.push(perform(job).finally(() => signal.resolve('Exited before signaling readiness.')));
      busy.set(job, signal.promise.then(reason => {
        if (skipped()) return;
        if (reason) return fail(job, reason);
        log('\n✓ ' + job.execution.task.name + ' ready. Watching for changes.\n');
      }));
    }
    return busy.get(job);
  }
  async function perform(job) {
    const { execution, children } = job;
    const { id, task } = execution;
    if (skipped()) return;
    try {
      await reserve(job, api);
      if (!job.plan) {
        await api.$onDidStartTask(execution, -1, task.definition);
      }
      const depends = child => {
        if (!busy.has(child)) tell(job, 'dependsOnStarted');
        return start(child);
      };
      if (task.order === 'sequence') {
        for (const child of children) {
          await depends(child);
          if (skipped()) return;
        }
      } else await Promise.all(children.map(depends));
      if (!skipped() && !job.plan) for (const kind of ['acquiredInput', 'end']) tell(job, kind);
      if (skipped() || !job.plan) return;
      active.add(job);
      job.started = true;
      let end;
      await run(job, api, event => {
        if (event.op === 'started') log('\n▶ ' + task.name + '\n');
        else if (event.op === 'output') emit(event);
        else end = event;
      }, terminals, tell);
      if (end.error || end.cancelled || (end.code != null && end.code !== 0)) {
        await fail(job, end.error ?? 'Exit code ' + end.code, end.code);
      }
    } catch (error) {
      await fail(job, error.message);
    } finally {
      active.delete(job);
      // A dependency can fail before the command itself launches. Release
      // what waits for it too.
      if (!job.started) {
        try { await api.$OnDidEndTask(execution); }
        catch (error) { await fail(job, error.message); }
      }
    }
  }
  try {
    await start(root);
    if (watchers.length) {
      if (!skipped() && group.session) {
        group.session.resolve();
      } else if (!skipped() && (group.phase || root.plan && !root.watch)) {
        await finishWatchers(group);
      }
      await Promise.all(watchers);
    }
  } finally {
    emit({ op: 'ended', code: 0, ...failed, cancelled: !!group.cancelled });
  }
}
