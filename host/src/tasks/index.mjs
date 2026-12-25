import { slowTask, startsAnyway } from './before-debug.mjs';
import { customize, means, taskDefinitions } from './definitions.mjs';
import { identity, matchesTask, refreshTask, rememberTask } from './repeat.mjs';
import { createHash } from 'node:crypto';
import { join, relative } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { createProblemMatchers } from './problems.mjs';
import { inputDefinitions, taskInputs } from './inputs.mjs';
import { automation, fileScope, folderOrigin, taskFolder, unchanged, visiblePlan, workspaceTasks } from './configuration.mjs';
import { firstFolder } from '../workspace.mjs';
import { createTaskSystems } from './systems.mjs';
import { completeCustomExecution } from './terminals.mjs';
import { told } from './told.mjs';
import { limitOf, runToEnd } from './limits.mjs';
import { defaultTasks } from './defaults.mjs';
import { raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { localProgressId } from '../ui-native.mjs';
import { finishWatchers, matchTask, prepareGroup, preparePlans, runGroup, stopGroup } from './dependencies.mjs';

// How long an extension may take to start or to list its tasks.
const PATIENCE = 5000;
const READY = Symbol('ready');
const fingerprint = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');

export function createTasks({ ext, menus, activate, resolveInputs, workspace, terminals, extensions, activeFile, diagnostics, isOpen,
  userFile, send, request, report, dispatch: run, setting, ownSetting, ui, openFile, showProblems }) {
  const api = { __proto__: ext.ExtHostTask, $onDidStartTask: ({ id, task }, ...about) =>
    ext.ExtHostTask.$onDidStartTask({ id, task: told(task, workspace) }, ...about) };
  const systems = createTaskSystems(api, workspace, menus);
  const providers = new Map();
  const known = new Map();
  const discovered = new WeakSet();
  const detected = new WeakSet();
  const groups = new Map();
  const aliases = new Map();
  const completed = new Map(), repeating = new Map(), panes = new Map();
  let slow, previous, generation = 0, lastFolderToken = 0;
  const catalogs = new WeakMap();
  const emit = event => send({ type: 'task', event });
  const definitions = taskDefinitions(extensions, text => emit({ op: 'log', level: 'error', text }));
  const enabled = type => menus.taskEnabled(definitions.kinds.get(type)?.when);
  const warn = error => {
    if (!error.quiet) send({ type: 'message', level: 'warn', text: error.message });
    emit({ op: 'log', level: 'warning', text: error.message });
  };
  // What goes wrong is in the log of the tasks as well.
  const dispatch = work => run(work.catch(error => {
    emit({ op: 'log', level: 'error', text: error.message });
    throw error;
  }));
  const matchers = createProblemMatchers({ workspace, extensions, diagnostics, isOpen, warn });
  const multi = () => !!workspace.configuration || workspace.folders.length > 1;
  function sourceLabel(task, label) {
    const folder = multi() && taskFolder(task, workspace);
    return folder ? folder.name + ' · ' + label : label;
  }
  let disconnected = false;

  async function fetchTasks(filter, includeHidden = false) {
    const started = generation;
    const include = type => !filter?.type || type === filter.type;
    const isNamed = task => !!filter?.type && task.source.label === filter.type;
    const jsonSupported = await systems.jsonSupported();
    let configured = (await workspaceTasks(workspace, warn, systems, userFile))
      .filter(task => enabled(task.definition.type) && (jsonSupported || !task.execution));

    const needed = configured.some(t => t.dependencies && include(t.definition.type)) ? () => true : include;
    configured = configured.filter(t => needed(t.definition.type));
    const types = new Set(['*', ...configured.map(t => t.definition.type)]);
    for (const type of definitions.kinds.keys()) if (needed(type) && enabled(type)) types.add(type);
    if (filter?.type && enabled(filter.type)) types.add(filter.type);
    await raceTimeout(Promise.all([...types].map(type => activate('onTaskType:' + type))), PATIENCE);
    const valid = Object.fromEntries([...types, ...providers.values()].filter(enabled).map(type => [type, true]));
    const given = [], collected = [];
    const asked = [...providers].filter(([, type]) => needed(type) && enabled(type)).map(async ([handle, type]) => {
      const late = () => definitions.tell(`The task provider for "${type}" tasks takes too long. Its tasks are left out.`);
      return [type, await raceTimeout(api.$provideTasks(handle, valid).catch(warn), PATIENCE, late)];
    });
    for (const [type, provided] of await Promise.all(asked)) {
      const other = provided?.tasks.find(task => task.definition.type !== type);
      if (other) definitions.tell(`The task provider for "${type}" tasks unexpectedly provided a task of type "${other.definition.type}".`);
      for (const task of provided?.tasks ?? []) {
        const definition = definitions.complete(task.definition);
        if (!definition) continue;
        task._id = fingerprint(task);
        task.definition = definition;
        if (definition.type === type) detected.add(task);
        if (needed(definition.type) || isNamed(task)) given.push(task);
      }
    }
    const folderOf = task => taskFolder(task, workspace) ?? (multi() ? undefined : workspace.folders[0]);
    for (let task of configured) {
      if (!task.execution && !task.compound) {
        const definition = definitions.complete(task.definition);
        if (!definition) continue;
        task.definition = definition;
        let resolved = given.find(other => means(task, other, folderOf));
        for (const [handle, type] of resolved ? [] : providers) {
          if (type === definition.type) resolved = await api.$resolveTask(handle, task).catch(error => definitions.tell(error.message));
          if (resolved) break;
        }
        if (resolved) {
          task = { ...customize(resolved, task), _id: resolved._id ?? fingerprint(resolved),
            [inputDefinitions]: task[inputDefinitions], [folderOrigin]: task[folderOrigin], [fileScope]: task[fileScope] };
        }
      }
      collected.push(task);
    }
    const own = new Set(collected);
    collected.push(...given);
    if (started !== generation) return [];
    const result = new Map();
    for (const task of collected) {
      if (!systems.supports(task) || !enabled(task.definition.type)) continue;
      if (task.source.scope?.scheme && !taskFolder(task, workspace)) continue;
      task._id ??= fingerprint(task);
      // A task of tasks.json stands in for the same one of an extension.
      if (own.has(result.get(task._id)) && !own.has(task)) continue;
      known.set(task._id, task);
      discovered.add(task);
      result.set(task._id, task);
    }
    // Preserve handles returned by recent fetchTasks calls across refreshes.
    while (known.size > Math.max(1024, result.size)) known.delete(known.keys().next().value);
    const catalog = [...result.values()];
    for (const task of catalog) if (task.dependencies) catalogs.set(task, catalog);
    return catalog.filter(task => (includeHidden || !task.hidden) && (include(task.definition.type) || isNamed(task)));
  }

  // Reserve before opening any prompts. Identical labels from other folders
  // and provider definitions with different parameters are independent. Tells
  // if the task has a place, which can take the end of another run.
  async function reserve(group, folderToken) {
    const task = group.execution.task, limit = limitOf(task), started = generation;
    group.identity = identity(task);
    for (;;) {
      const matching = [...groups.values()].filter(other => other.identity === group.identity &&
        isDeepStrictEqual(other.execution.task.definition, task.definition));
      if (matching.length < limit) {
        group.left = Promise.withResolvers();
        groups.set(group.run, group);
        return true;
      }
      if (folderToken) return false;
      emit({ op: 'reveal', run: matching.at(-1).run });
      if (group.phase) throw new Error('Task “' + task.name + '” has reached its instance limit (' + limit + ').');
      const old = await runToEnd(task, matching, { request, send });
      if (!old || disconnected || started !== generation) return false;
      repeating.delete(old.run);
      await stopGroup(old);
      // An extension can have a permission that it never used.
      if (old.approved && !old.started) release(old);
      await old.left.promise;
      if (disconnected || started !== generation) return false;
    }
  }

  function release(group) {
    group.cancel?.dispose();
    groups.delete(group.run);
    group.left?.resolve();
    if (group.saved) {
      // Keep only standalone task locators, never debug-owned watches or
      // approval credentials. Plans are there if a task asks for the same again.
      completed.set(group.run, group.saved);
      if (completed.size > 32) completed.delete(completed.keys().next().value);
    }
  }

  function checkAvailable(group) {
    for (const { execution: { task } } of group.ordered) {
      if (!systems.supports(task) || !enabled(task.definition.type)) {
        throw new Error('Task execution is unavailable for ' + task.name);
      }
    }
  }

  // Always bind consent to one immutable launch plan. Even executeTask calls
  // originating in an extension must go through the native review panel.
  async function prepare(value, debug, folderToken, plans) {
    if (disconnected) throw new Error('The workbench has closed');
    const task = value.definition ? value : known.get(value.id) ?? aliases.get(value.id);
    if (!task) throw new Error('Task is no longer available. Refresh the task list.');
    const group = prepareGroup(task, catalogs.get(task), workspace, fingerprint, debug?.phase);
    try {
      checkAvailable(group);
      if (!await reserve(group, folderToken)) return;
      for (const job of group.ordered) job.earlier = plans?.get(planKey(job.execution.task));
      group.cancel = debug?.token.onCancellationRequested(() => stopGroup(group).catch(report));
      const file = debug ? debug.file : activeFile();
      const source = task => [folderToken ? 'Folder open' : debug?.phase, sourceLabel(task, task.source.extensionId ?? task.source.label)]
        .filter(Boolean).join(' · ');
      const folder = task => taskFolder(task, workspace)?.uri ?? firstFolder(workspace);
      const inputs = await taskInputs(group.ordered.filter(job => !job.earlier), task => ({
        run: group.run, name: task.name, source: source(task), cwd: folder(task).fsPath, folderToken,
      }), (task, variables) => systems.resolveVariables(folder(task), variables));
      if (!await resolveInputs(inputs.prompts, group.consent.token) || disconnected || group.cancelled) return;
      await preparePlans(group, workspace, file, matchers, inputs, systems, ownSetting(automation));
      if (disconnected || group.cancelled) return;
      for (const [index, job] of group.reviews.entries()) {
        const { execution: { task } } = job, prepared = visiblePlan(job.plan);
        const result = await request({
          type: 'taskConfirm', run: group.run, name: task.name, folderToken,
          source: source(task),
          more: index + 1 < group.reviews.length,
          ...(group.reviews.length > 1 ? { step: index + 1, total: group.reviews.length } : {}),
          cwd: prepared.cwd, command: prepared.custom ? [] : [prepared.executable, ...prepared.args],
          definition: prepared.custom ? JSON.stringify(task.definition) : undefined, environment: prepared.keys,
        }, group.consent.token);
        if (!result.ok || result.value !== true || disconnected || group.cancelled) return;
      }
      if (folderToken) {
        if (!group.reviews.length || !await unchanged(task[folderOrigin]).catch(() => false)) {
          group.cancelled = true;
          warn(new Error('Folder-open task changed or is unavailable. Run Task to review it again.'));
          return;
        }
        if (disconnected || group.cancelled) return;
      }
      // Providers can lose execution support while a review is open.
      checkAvailable(group);
      group.approved = true;
      return group;
    } finally {
      group.consent.dispose();
      if ((group.cancelled || (folderToken && !group.approved)) && !disconnected) {
        emit({ op: 'ended', run: group.run, cancelled: true });
      }
      if (!group.approved) release(group);
    }
  }

  function begin(job) {
    if (!job?.approved || job.started || groups.get(job.run) !== job || disconnected) {
      throw new Error('Task execution was not approved');
    }
    job.started = true;
    if (!job.phase) {
      const task = job.execution.task;
      previous = job.saved = rememberTask(task, discovered.has(task), job.run);
      if (task.runOptions?.reevaluateOnRerun === false) {
        previous.plans = new Map(job.reviews.map(step => [planKey(step.execution.task), step.plan]));
      }
    }
    for (const step of job.ordered) {
      // Tasks reconstructed from native CustomExecution events can be
      // submitted again through executeTask using their fresh handle.
      if (step.callback) {
        aliases.set(step.execution.id, step.execution.task);
        if (aliases.size > 1024) aliases.delete(aliases.keys().next().value);
      }
    }
    // Keep which run each terminal belongs to.
    const owned = terminals.desktopTask && { ...terminals, async desktopTask(...args) {
      const pane = await terminals.desktopTask(...args);
      panes.set(pane.id, job.run);
      if (panes.size > 1024) panes.delete(panes.keys().next().value);
      return pane;
    } };
    let outcome;
    const done = runGroup(job, api, event => {
      if (event.op === 'ended') outcome = event;
      if (event.op === 'started') event.repeatable = !job.phase;
      emit({ ...event, run: job.run });
    }, owned || terminals).then(() => outcome).finally(() => release(job));
    job.done = done;
    return { job, done };
  }

  // A plan is for one task as it was in its file.
  const planKey = task => identity(task) + fingerprint([task.definition, task.execution]);

  async function launch(task, plans) {
    const group = await prepare(task, undefined, undefined, plans);
    if (group) dispatch(begin(group).done);
  }

  // A debugger must wait for the whole reviewed graph, including process exit,
  // diagnostics and extension callbacks. Never use the active editor's folder
  // to resolve a label belonging to a different launch configuration.
  async function runDebugTask({ phase, ref, folderUri, file, token }) {
    if (disconnected || token.isCancellationRequested) return false;
    const tasks = await fetchTasks(undefined, true);
    if (disconnected || token.isCancellationRequested) return false;
    // The user's own tasks are there for every launch configuration.
    const candidates = multi() ? tasks.filter(task => task.source.scope === TaskScope.Global || (folderUri
      ? taskFolder(task, workspace)?.uri.toString() === folderUri.toString()
      : task.source.scope === TaskScope.Workspace)) : tasks;
    const task = matchTask(candidates, ref, phase);
    const group = await prepare(task, { phase, file, token });
    if (!group) return false;
    const { job, done } = begin(group);
    if (phase !== 'preLaunchTask') {
      const result = await done;
      if (!result || result.cancelled || disconnected || token.isCancellationRequested) return false;
      if (!failed(result, job)) return true;
      const reason = result.error || (result.code ? 'Exit code ' + result.code : 'Errors reported by a problem matcher.');
      warn(new Error(phase + ' “' + task.name + '” failed. ' + reason));
      return false;
    }
    const cancelled = () => disconnected || job.cancelled || token.isCancellationRequested;
    const isReady = job.session?.promise.then(() => READY);
    const waits = setting('debug.hideSlowPreLaunchWarning') === true ? undefined
      : slowTask(task.name, { progress: ui.services.MainThreadProgress, id: localProgressId(), request, source: new CancellationTokenSource() });
    slow = waits;
    let result;
    try {
      result = await Promise.race([done, isReady, waits?.answer].filter(Boolean));
    } finally {
      waits?.dispose();
      if (slow === waits) slow = undefined;
    }
    if (result === READY) {
      const cleanup = async () => {
        await finishWatchers(job);
        await done;
      };
      const starts = !cancelled() && (!hasErrors(job) || await decide(task, { hasErrors: true }, token));
      if (starts && !cancelled()) return { cleanup, isRunning: () => groups.has(job.run) };
      await cleanup();
      return false;
    }
    if (result?.starts != null) {
      // The user does not want to wait. The task goes on beside the program.
      if (result.starts && !cancelled()) {
        dispatch(done);
        return true;
      }
      await stopGroup(job);
      if (result.configures) await configure(task);
      return false;
    }
    if (!result || result.cancelled || cancelled()) return false;
    // Code - OSS trusts the exit code more than the messages.
    if (!result.error && (result.code === 0 || !failed(result, job))) return true;
    return await decide(task, { ...result, hasErrors: hasErrors(job) }, token) && !cancelled();
  }

  const hasErrors = job => job.reviews.some(step => step.hasErrors || step.readyErrors);
  const failed = (result, job) => result.error || (result.code != null && result.code !== 0) || hasErrors(job);

  function decide(task, result, token) {
    return startsAnyway(task.name, result, { mode: setting('debug.onTaskErrors'), ask: ui.modalMessage, showProblems, token });
  }

  function configure(task) {
    const file = task.source.scope === TaskScope.Workspace && workspace.configuration?.fsPath;
    const folder = taskFolder(task, workspace)?.uri ?? firstFolder(workspace);
    return openFile(file || join(folder.fsPath, '.vscode', 'tasks.json')).catch(report);
  }

  // Look up the exact run before waiting for a picker. A stale click must
  // never target a newer launch with a matching name.
  async function select(action, filter, run) {
    const restart = action === 'restart';
    const matches = [...groups.values()].filter(group => (run == null || group.run === run)
      && (!restart || (group.started && !group.phase)) && matchesTask(group.execution.task, filter));
    if (!matches.length) {
      if (run == null && action !== 'show') send({ type: 'message', level: 'info',
        text: restart ? 'No matching standalone task is running.' : 'No matching task is running.' });
      return;
    }
    if (matches.length === 1) return matches[0];
    const title = restart ? 'Restart Running Task' : action === 'show' ? 'Show Running Tasks' : 'Terminate Task';
    const selection = await request({
      type: 'pick', title, placeholder: 'Select a running task',
      items: matches.map(({ execution: { task }, phase }, index) => ({
        handle: index, label: task.name,
        description: [sourceLabel(task, task.source.label), phase, '#' + (index + 1)].filter(Boolean).join(' · '),
      })),
    });
    const group = selection.ok && matches[selection.value];
    if (group && groups.get(group.run) === group) return group;
  }

  async function showTasks(filter) {
    if (!groups.size) return emit({ op: 'reveal' });
    const group = await select('show', filter);
    if (group) emit({ op: 'reveal', run: group.run });
  }

  async function repeat(running, run) {
    if (disconnected) return;
    const saved = running ? running.saved : run == null ? previous : completed.get(run);
    // A stale panel can outlive its history entry. Never fall back to
    // another task when a particular completed run was requested.
    if (run != null && !saved) return;
    if (!saved) return choose();
    const key = running?.run ?? run ?? 'rerun';
    if (repeating.has(key)) return;
    const ticket = {};
    repeating.set(key, ticket);
    try {
      if (running) {
        await stopGroup(running);
        await running.done;
      }
      if (disconnected || repeating.get(key) !== ticket) return;
      const task = await refreshTask(saved, fetchTasks);
      if (disconnected || repeating.get(key) !== ticket) return;
      if (!task) {
        send({ type: 'message', level: 'warn',
          text: 'Cannot uniquely identify “' + saved.name + '” in its original workspace folder. Choose a task again.' });
        return;
      }
      return launch(task, saved.plans);
    } finally {
      if (repeating.get(key) === ticket) repeating.delete(key);
    }
  }

  async function restart(filter, run) {
    const group = await select('restart', filter, run);
    if (group && !group.cancelled) await repeat(group);
  }

  // Which run a terminal belongs to. The user can choose it long after the end.
  async function rerunTerminal(id) {
    const run = panes.get(id);
    const group = groups.get(run);
    if (group ? group.started && !group.phase : completed.has(run)) {
      return group ? restart(undefined, run) : repeat(undefined, run);
    }
    send({ type: 'message', level: 'info', text: group ? 'This task belongs to a debug session.' : 'The task of this terminal cannot run again. Choose it with Run Task.' });
  }

  async function stopTask(filter, run) {
    if (filter === 'terminateAll') return stopAll();
    if (run != null) repeating.delete(run);
    const group = await select('stop', filter, run);
    if (!group) return;
    repeating.delete(group.run);
    await stopGroup(group);
  }

  function stopAll(force = false) {
    generation++;
    repeating.clear();
    return Promise.all([...groups.values()].map(group => stopGroup(group, force)));
  }

  function restartAll() {
    return Promise.all([...groups.values()].filter(group => group.started && !group.phase && !group.cancelled)
      .map(group => repeat(group)));
  }

  // Never select by name alone. This route is private to the native task
  // picker and cannot be invoked via commands.executeCommand. Provider-only
  // tasks have no local configuration origin, regardless of their runOn flag.
  async function folderOpen({ token, folder, index, digest, label, configPath }) {
    if (!Number.isSafeInteger(token) || token <= lastFolderToken) return;
    lastFolderToken = token;
    const start = generation;
    try {
      const catalog = await fetchTasks(undefined, true);
      if (disconnected || start !== generation) return;
      const task = catalog.find(task => {
        const origin = task[folderOrigin];
        if (!origin || origin.folder !== folder || origin.index !== index ||
          origin.digest !== digest || task.name !== label || typeof configPath !== 'string' ||
          relative(origin.path, configPath) !== '') return false;
        return folder === null ? task.source.scope === TaskScope.Workspace :
          taskFolder(task, workspace) === workspace.folders[folder];
      });
      if (!task || !await unchanged(task[folderOrigin]).catch(() => false)) {
        warn(new Error('Folder-open task changed or is unavailable. Run Task to review it again.'));
        return;
      }
      if (disconnected || start !== generation) return;
      const group = await prepare(task, undefined, token);
      if (group && !disconnected && start === generation) dispatch(begin(group).done);
    } finally {
      if (!disconnected) emit({ op: 'folderReviewed', token });
    }
  }

  // Discovery is opt-in. Return provider definitions, never the execution
  // object, and let the trusted native picker validate and review each edit.
  async function detect({ token, folder }) {
    const items = [];
    try {
      const requested = folder == null ? undefined : workspace.folders[folder];
      if (!requested && folder != null) return;
      for (const task of await fetchTasks()) {
        if (!detected.has(task) || ['shell', 'process'].includes(task.definition.type)) continue;
        const scope = taskFolder(task, workspace);
        if (scope ? scope !== requested :
          task.source.scope !== TaskScope.Workspace || (multi() && requested)) continue;
        const item = { label: task.name, definition: task.definition };
        if (JSON.stringify(item).length <= 2048) items.push(item);
        if (items.length >= 200) break;
      }
    } finally {
      if (!disconnected) emit({ op: 'detected', token, items });
    }
  }

  async function choose(group, filter) {
    const selectionGeneration = generation;
    let available = (await fetchTasks()).filter(task => !group || task.group?._id === group);
    if (disconnected || generation !== selectionGeneration) return;
    if (filter) {
      const exact = available.filter(task => matchesTask(task, filter));
      if (exact.length === 1) {
        return launch(exact[0]);
      }
      available = exact.length ? exact : available.filter(task => matchesTask(task, filter, true));
    }
    if (!available.length) {
      send({ type: 'message', level: 'info', text: 'No matching tasks. Add tasks to .vscode/tasks.json or load a task provider.' });
      return;
    }
    if (group && !filter) {
      const defaults = defaultTasks(available, activeFile(), workspace);
      // launch always goes through review. Ambiguities retain the task picker.
      if (defaults.length === 1) return launch(defaults[0]);
      if (defaults.length) available = defaults;
    }
    const selection = await request({
      type: 'pick', title: 'Run Task', placeholder: 'Select a task to review',
      items: available.map((task, handle) => ({ handle, label: task.name,
        description: [sourceLabel(task, task.source.label), task.detail].filter(Boolean).join(' · ') })),
    });
    const task = selection.ok && available[selection.value];
    if (task && !disconnected && generation === selectionGeneration) return launch(task);
  }

  return {
    closed: matchers.closed, choose, runDebugTask, resolveVariables: systems.resolveVariables,
    /** The button in the status bar while a program waits for its task. */
    cancelProgress(id) {
      if (!slow || slow.id !== id) return false;
      dispatch(slow.choose());
      return true;
    },
    workspaceChanged() {
      // Keep already-running processes alive. Discard stale pickers and
      // handles, and never apply a pending approval to another folder.
      generation++;
      known.clear();
      aliases.clear();
      repeating.clear();
      for (const group of groups.values()) {
        if (group.started) continue;
        if (group.approved) {
          group.approved = false;
          release(group);
        } else {
          stopGroup(group).catch(report);
        }
      }
    },
    commands: new Map([
      ['workbench.action.tasks.runTask', filter => choose(undefined, filter)],
      ['workbench.action.tasks.build', () => choose('build')],
      ['workbench.action.tasks.test', () => choose('test')],
      ['workbench.action.tasks.clean', () => choose('clean')],
      ['workbench.action.tasks.rebuild', () => choose('rebuild')],
      ['workbench.action.tasks.reRunTask', () => repeat()],
      ['workbench.action.tasks.restartTask', filter => restart(filter)],
      ['workbench.action.tasks.rerunAllRunningTasks', restartAll],
      ['workbench.action.tasks.showTasks', filter => showTasks(filter)],
      ['workbench.action.tasks.terminate', filter => stopTask(filter)],
    ]),
    handle(event) {
      if (event.op === 'stop') dispatch(stopTask(undefined, event.run));
      if (event.op === 'stopAll') dispatch(stopAll());
      if (event.op === 'restart') dispatch(restart(undefined, event.run));
      if (event.op === 'restartAll') dispatch(restartAll());
      if (event.op === 'rerun') dispatch(repeat(undefined, event.run));
      if (event.op === 'rerunTerminal') dispatch(rerunTerminal(event.terminal));
      if (event.op === 'pick') dispatch(choose(event.group));
      if (event.op === 'detect') dispatch(detect(event));
      if (event.op === 'folderOpen') dispatch(folderOpen(event));
    },
    shutdown() {
      disconnected = true;
      return stopAll(true).catch(report);
    },
    service: {
      ...systems.service,
      $customExecutionComplete: (id, result) => completeCustomExecution(groups, id, result),
      $registerTaskProvider(handle, type) { providers.set(handle, type); },
      $unregisterTaskProvider(handle) { providers.delete(handle); },
      $createTaskId: fingerprint,
      $fetchTasks: async filter => (await fetchTasks(filter, true)).map(task => told(task, workspace)),
      async $getTaskExecution(value) {
        const group = await prepare(value);
        if (!group) throw new Error('Task run cancelled');
        // Require both the approved task and its unique launch handle.
        group.approvedKey = fingerprint(value);
        return group.execution;
      },
      $executeTask(value, run) {
        const group = groups.get(run);
        if (!group || group.approvedKey !== fingerprint(value)) throw new Error('Task execution was not approved');
        group.approvedKey = undefined;
        group.root.callback = undefined;
        dispatch(begin(group).done);
        return group.execution;
      },
      $terminateTask(id) {
        for (const group of groups.values()) {
          if (group.ids.has(id)) return stopTask(undefined, group.run);
        }
      },
    },
  };
}
