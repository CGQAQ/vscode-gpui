import { createHash, randomUUID } from 'node:crypto';
import { workspaceTasks, plan } from './configuration.mjs';
import { run, stop } from './runner.mjs';

const fingerprint = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');

export function createTasks({ ext, activate, workspace, terminals, extensions, activeFile, send, request, report, dispatch }) {
  const api = ext.ExtHostTask;
  const providers = new Map();
  const known = new Map();
  const definitions = extensions.flatMap(e => e.contributes?.taskDefinitions ?? []);
  const emit = event => send({ type: 'task', event });
  const warn = error => send({ type: 'message', level: 'warn', text: error.message });
  let current;
  let disconnected = false;

  async function fetchTasks(filter) {
    const include = type => !filter?.type || type === filter.type;
    let configured = [];
    try { configured = (await workspaceTasks(workspace)).filter(t => include(t.definition.type)); }
    catch (error) { warn(error); }

    const types = new Set(['*', ...definitions.map(d => d.type).filter(include),
      ...configured.map(t => t.definition.type)]);
    if (filter?.type) types.add(filter.type);
    await Promise.all([...types].map(type => activate('onTaskType:' + type)));
    const valid = Object.fromEntries([...types, ...providers.values()].map(type => [type, true]));
    const collected = [];
    for (let task of configured) {
      if (!task.execution && !task.unsupported) {
        for (const [handle, type] of providers) {
          if (type !== task.definition.type) continue;
          const resolved = await api.$resolveTask(handle, task).catch(warn);
          if (resolved) {
            task = { ...resolved, _id: fingerprint(resolved), name: task.name, group: task.group ?? resolved.group,
              detail: task.detail ?? resolved.detail };
            break;
          }
        }
      }
      collected.push(task);
    }
    for (const [handle, type] of providers) {
      if (!include(type)) continue;
      const provided = await api.$provideTasks(handle, valid).catch(warn);
      if (provided) collected.push(...provided.tasks.filter(t => include(t.definition.type)));
    }
    const result = new Map();
    for (const task of collected) {
      task._id ??= fingerprint(task);
      known.set(task._id, task);
      result.set(task._id, task);
    }
    // Preserve handles returned by recent fetchTasks calls across refreshes.
    while (known.size > Math.max(1024, result.size)) known.delete(known.keys().next().value);
    return [...result.values()];
  }

  // Always bind consent to one immutable launch plan. Even executeTask calls
  // originating in an extension must go through the native review panel.
  async function prepare(value) {
    if (disconnected) throw new Error('The workbench has closed');
    if (current) throw new Error('A task is already running or awaiting review');
    const task = value.definition ? value : known.get(value.id);
    if (!task) throw new Error('Task is no longer available. Refresh the task list.');
    const prepared = plan(task, workspace, activeFile());
    // CustomExecution callbacks are stored upstream under the $createTaskId key.
    const id = prepared.custom ? (task._id ?? fingerprint(task)) : randomUUID();
    const execution = { id, task };
    const job = { execution, plan: prepared, key: fingerprint(value) };
    current = job;
    try {
      const result = await request({
        type: 'taskConfirm', name: task.name, source: task.source.extensionId ?? task.source.label,
        cwd: prepared.cwd, command: prepared.custom ? [] : [prepared.executable, ...prepared.args],
        definition: prepared.custom ? JSON.stringify(task.definition) : undefined, environment: prepared.keys,
      });
      if (!result.ok || result.value !== true || disconnected || job.cancelled) return;
      job.approved = true;
      return execution;
    } finally {
      if (!job.approved) current = undefined;
    }
  }

  function execute(value) {
    const job = current;
    if (!job?.approved || job.started || job.key !== fingerprint(value) || disconnected) {
      throw new Error('Task execution was not approved');
    }
    job.started = true;
    dispatch(run(job, api, emit, terminals).finally(() => { current = undefined; }));
    return job.execution;
  }

  async function choose(group, label) {
    if (current) throw new Error('Finish the current task first');
    const available = (await fetchTasks()).filter(task =>
      (!group || task.group?._id === group) && (!label || task.name === label));
    if (!available.length) {
      send({ type: 'message', level: 'info', text: 'No matching tasks. Add tasks to .vscode/tasks.json or load a task provider.' });
      return;
    }
    const selection = await request({
      type: 'pick', title: 'Run Task', placeholder: 'Select a task to review',
      items: available.map((task, handle) => ({ handle, label: task.name,
        description: [task.source.label, task.detail].filter(Boolean).join(' · ') })),
    });
    const task = selection.ok && available[selection.value];
    if (task && await prepare(task)) execute(task);
  }

  return {
    choose,
    handle(event) {
      if (event.op === 'stop') return stop(current);
      if (event.op === 'pick') dispatch(choose(event.group));
    },
    shutdown() {
      disconnected = true;
      try { stop(current, true)?.catch(report); } catch (error) { report(error); }
    },
    service: {
      $registerTaskSystem() {}, $registerSupportedExecutions() {},
      $registerTaskProvider(handle, type) { providers.set(handle, type); },
      $unregisterTaskProvider(handle) { providers.delete(handle); },
      $createTaskId: fingerprint,
      $fetchTasks: fetchTasks,
      async $getTaskExecution(value) {
        const execution = await prepare(value);
        if (!execution) throw new Error('Task run cancelled');
        return execution;
      },
      $executeTask: execute,
      $terminateTask(id) {
        if (current?.execution.id === id) return stop(current);
      },
    },
  };
}
