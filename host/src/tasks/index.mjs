import { matchesTask, refreshTask, rememberTask } from './repeat.mjs';
import { createHash } from 'node:crypto';
import { createProblemMatchers } from './problems.mjs';
import { inputDefinitions, taskInputs } from './inputs.mjs';
import { taskFolder, workspaceTasks } from './configuration.mjs';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { finishWatchers, matchTask, prepareGroup, preparePlans, runGroup, stopGroup } from './dependencies.mjs';

const fingerprint = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');

export function createTasks({ ext, activate, resolveInputs, workspace, terminals, extensions, activeFile, diagnostics, isOpen,
  send, request, report, dispatch }) {
  const api = ext.ExtHostTask;
  const providers = new Map();
  const known = new Map();
  const discovered = new WeakSet();
  let previous, repeating;
  const catalogs = new WeakMap();
  const definitions = extensions.flatMap(e => e.contributes?.taskDefinitions ?? []);
  const emit = event => send({ type: 'task', event });
  const warn = error => send({ type: 'message', level: 'warn', text: error.message });
  const matchers = createProblemMatchers({ workspace, extensions, diagnostics, isOpen, warn });
  const multi = !!workspace.configuration || workspace.folders.length > 1;
  function sourceLabel(task, label) {
    const folder = multi && taskFolder(task, workspace);
    return folder ? folder.name + ' · ' + label : label;
  }
  let current;
  let disconnected = false;

  async function fetchTasks(filter, includeHidden = false) {
    const include = type => !filter?.type || type === filter.type;
    let configured = await workspaceTasks(workspace, warn);

    const needed = configured.some(t => t.dependencies && include(t.definition.type)) ? () => true : include;
    configured = configured.filter(t => needed(t.definition.type));
    const types = new Set(['*', ...definitions.map(d => d.type).filter(needed),
      ...configured.map(t => t.definition.type)]);
    if (filter?.type) types.add(filter.type);
    await Promise.all([...types].map(type => activate('onTaskType:' + type)));
    const valid = Object.fromEntries([...types, ...providers.values()].map(type => [type, true]));
    const collected = [];
    for (let task of configured) {
      if (!task.execution && !task.compound) {
        for (const [handle, type] of providers) {
          if (type !== task.definition.type) continue;
          const resolved = await api.$resolveTask(handle, task).catch(warn);
          if (resolved) {
            task = { ...resolved, _id: fingerprint(resolved), name: task.name, group: task.group ?? resolved.group,
              isBackground: task.isBackground ?? resolved.isBackground,
              configuredMatchers: task.configuredMatchers, [inputDefinitions]: task[inputDefinitions],
              detail: task.detail ?? resolved.detail, dependencies: task.dependencies, order: task.order, hidden: task.hidden };
            break;
          }
        }
      }
      collected.push(task);
    }
    for (const [handle, type] of providers) {
      if (!needed(type)) continue;
      const provided = await api.$provideTasks(handle, valid).catch(warn);
      if (provided) collected.push(...provided.tasks.filter(t => needed(t.definition.type)));
    }
    const result = new Map();
    for (const task of collected) {
      task._id ??= fingerprint(task);
      known.set(task._id, task);
      discovered.add(task);
      result.set(task._id, task);
    }
    // Preserve handles returned by recent fetchTasks calls across refreshes.
    while (known.size > Math.max(1024, result.size)) known.delete(known.keys().next().value);
    const catalog = [...result.values()];
    for (const task of catalog) if (task.dependencies) catalogs.set(task, catalog);
    return catalog.filter(task => (includeHidden || !task.hidden) && include(task.definition.type));
  }

  // Always bind consent to one immutable launch plan. Even executeTask calls
  // originating in an extension must go through the native review panel.
  async function prepare(value, debug) {
    if (disconnected) throw new Error('The workbench has closed');
    if (current) throw new Error('A task is already running or awaiting review');
    const task = value.definition ? value : known.get(value.id);
    if (!task) throw new Error('Task is no longer available. Refresh the task list.');
    const group = prepareGroup(task, catalogs.get(task), workspace, fingerprint, debug?.phase);
    group.cancel = debug?.token.onCancellationRequested(() => stopGroup(group).catch(report));
    current = group;
    try {
      const file = debug ? debug.file : activeFile();
      const source = task => [debug?.phase, sourceLabel(task, task.source.extensionId ?? task.source.label)]
        .filter(Boolean).join(' · ');
      const inputs = taskInputs(group.ordered, task => ({
        name: task.name, source: source(task), cwd: (taskFolder(task, workspace) ?? workspace.folders[0]).uri.fsPath,
      }));
      if (!await resolveInputs(inputs.prompts, group.consent.token) || disconnected || group.cancelled) return;
      preparePlans(group, workspace, file, matchers, inputs.values);
      group.key = fingerprint(value);
      for (const [index, job] of group.reviews.entries()) {
        const { plan: prepared, execution: { task } } = job;
        const result = await request({
          type: 'taskConfirm', name: task.name,
          source: source(task),
          more: index + 1 < group.reviews.length,
          ...(group.reviews.length > 1 ? { step: index + 1, total: group.reviews.length } : {}),
          cwd: prepared.cwd, command: prepared.custom ? [] : [prepared.executable, ...prepared.args],
          definition: prepared.custom ? JSON.stringify(task.definition) : undefined, environment: prepared.keys,
        }, group.consent.token);
        if (!result.ok || result.value !== true || disconnected || group.cancelled) return;
      }
      group.approved = true;
      return group.execution;
    } finally {
      group.consent.dispose();
      if (group.cancelled && !disconnected) emit({ op: 'ended', cancelled: true });
      if (!group.approved) {
        group.cancel?.dispose();
        current = undefined;
      }
    }
  }

  function begin(value) {
    const job = current;
    if (!job?.approved || job.started || job.key !== fingerprint(value) || disconnected) {
      throw new Error('Task execution was not approved');
    }
    job.started = true;
    if (!job.phase) {
      const task = job.execution.task;
      previous = rememberTask(task, discovered.has(task));
    }
    let outcome;
    const done = runGroup(job, api, event => {
      if (event.op === 'ended') outcome = event;
      emit(event.op === 'started' ? { ...event, repeatable: !job.phase } : event);
    }, terminals).then(() => outcome).finally(() => {
      job.cancel?.dispose();
      current = undefined;
    });
    job.done = done;
    return { job, done };
  }

  function execute(value) {
    const { job, done } = begin(value);
    dispatch(done);
    return job.execution;
  }

  // A debugger must wait for the whole reviewed graph, including process exit,
  // diagnostics and extension callbacks. Never use the active editor's folder
  // to resolve a label belonging to a different launch configuration.
  async function runDebugTask({ phase, ref, folderUri, file, token }) {
    if (disconnected || token.isCancellationRequested) return false;
    if (current) throw new Error('Finish the current task before running ' + phase);
    const tasks = await fetchTasks(undefined, true);
    if (disconnected || token.isCancellationRequested) return false;
    const candidates = multi ? tasks.filter(task => folderUri
      ? taskFolder(task, workspace)?.uri.toString() === folderUri.toString()
      : task.source.scope === TaskScope.Workspace) : tasks;
    const task = matchTask(candidates, ref, phase);
    if (!await prepare(task, { phase, file, token })) return false;
    const { job, done } = begin(task);
    if (job.session) {
      const ready = await Promise.race([job.session.promise.then(() => true), done.then(() => false)]);
      if (ready) {
        const cleanup = async () => {
          await finishWatchers(job);
          await done;
        };
        if (!disconnected && !job.cancelled && !token.isCancellationRequested) return { cleanup };
        await cleanup();
        return false;
      }
    }
    const result = await done;
    if (!result || result.cancelled || disconnected || token.isCancellationRequested) return false;
    if (result.error || (result.code != null && result.code !== 0) || job.reviews.some(step => step.hasErrors)) {
      const reason = result.error || (result.code ? 'Exit code ' + result.code : 'Errors reported by a problem matcher.');
      warn(new Error(phase + ' “' + task.name + '” failed. ' + reason));
      return false;
    }
    return true;
  }

  async function repeat(restart, filter) {
    if (repeating || disconnected) return;
    const running = current;
    if (restart) {
      if (!running?.started || running.phase || !matchesTask(running.execution.task, filter)) {
        send({ type: 'message', level: 'info', text: 'No matching standalone task is running.' });
        return;
      }
    } else if (running) {
      send({ type: 'message', level: 'info', text: 'A task is active. Use Restart Running Task to restart it.' });
      return;
    }
    if (!previous) return choose();
    const saved = previous;
    const ticket = repeating = {};
    try {
      if (running) {
        await stopGroup(running);
        await running.done;
      }
      if (disconnected || current || repeating !== ticket || previous !== saved) return;
      const task = await refreshTask(saved, fetchTasks);
      if (disconnected || current || repeating !== ticket || previous !== saved) return;
      if (!task) {
        send({ type: 'message', level: 'warn',
          text: 'Cannot uniquely identify “' + saved.name + '” in its original workspace folder. Choose a task again.' });
        return;
      }
      if (await prepare(task)) execute(task);
    } finally {
      if (repeating === ticket) repeating = undefined;
    }
  }

  function stopCurrent(filter) {
    if (current && filter !== 'terminateAll' && !matchesTask(current.execution.task, filter)) return;
    repeating = undefined;
    return stopGroup(current);
  }

  async function choose(group, filter) {
    if (current) throw new Error('Finish the current task first');
    let available = (await fetchTasks()).filter(task => !group || task.group?._id === group);
    if (filter) {
      const exact = available.filter(task => matchesTask(task, filter));
      if (exact.length === 1) {
        if (await prepare(exact[0])) execute(exact[0]);
        return;
      }
      available = exact.length ? exact : available.filter(task => matchesTask(task, filter, true));
    }
    if (!available.length) {
      send({ type: 'message', level: 'info', text: 'No matching tasks. Add tasks to .vscode/tasks.json or load a task provider.' });
      return;
    }
    if (multi && group) {
      const defaults = available.filter(task => task.group.isDefault === true);
      if (defaults.length === 1) {
        if (await prepare(defaults[0])) execute(defaults[0]);
        return;
      }
    }
    const selection = await request({
      type: 'pick', title: 'Run Task', placeholder: 'Select a task to review',
      items: available.map((task, handle) => ({ handle, label: task.name,
        description: [sourceLabel(task, task.source.label), task.detail].filter(Boolean).join(' · ') })),
    });
    const task = selection.ok && available[selection.value];
    if (task && await prepare(task)) execute(task);
  }

  return {
    choose, runDebugTask,
    commands: new Map([
      ['workbench.action.tasks.runTask', filter => choose(undefined, filter)],
      ['workbench.action.tasks.build', () => choose('build')],
      ['workbench.action.tasks.test', () => choose('test')],
      ['workbench.action.tasks.reRunTask', () => repeat(false)],
      ['workbench.action.tasks.restartTask', filter => repeat(true, filter)],
      ['workbench.action.tasks.rerunAllRunningTasks', () => repeat(true)],
      ['workbench.action.tasks.showTasks', () => emit({ op: 'reveal' })],
      ['workbench.action.tasks.terminate', stopCurrent],
    ]),
    handle(event) {
      if (event.op === 'stop') return stopCurrent();
      if (event.op === 'rerun' || event.op === 'restart') dispatch(repeat(event.op === 'restart'));
      if (event.op === 'pick') dispatch(choose(event.group));
    },
    shutdown() {
      disconnected = true;
      try { stopGroup(current, true)?.catch(report); } catch (error) { report(error); }
    },
    service: {
      $registerTaskSystem() {}, $registerSupportedExecutions() {},
      $registerTaskProvider(handle, type) { providers.set(handle, type); },
      $unregisterTaskProvider(handle) { providers.delete(handle); },
      $createTaskId: fingerprint,
      $fetchTasks: filter => fetchTasks(filter),
      async $getTaskExecution(value) {
        const execution = await prepare(value);
        if (!execution) throw new Error('Task run cancelled');
        return execution;
      },
      $executeTask: execute,
      $terminateTask(id) {
        if (current?.ids.has(id)) return stopGroup(current);
      },
    },
  };
}
