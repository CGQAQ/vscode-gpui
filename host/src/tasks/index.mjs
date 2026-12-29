import { slowTask, startsAnyway, startsUntold, untold } from './before-debug.mjs';
import { askForMatcher, asksForMatcher, saving } from './before-run.mjs';
import { fileUri, keyOf } from '../texts.mjs';
import { folderAround, forProvided, here, taskFiles, tasksOf, thereAt } from './computer.mjs';
import { createCustomizer, place } from './customize.mjs';
import { customize, means, taskDefinitions } from './definitions.mjs';
import { finishedText, isLong, taskEvents } from './events.mjs';
import { createTaskPicker } from './picker.mjs';
import { isSame, trace } from './recent.mjs';
import { identity, matchesTask, refreshTask, rememberTask } from './repeat.mjs';
import { createHash, randomUUID } from 'node:crypto';
import { basename, relative } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { taskMatchers } from './matchers.mjs';
import { createProblemMatchers } from './problems.mjs';
import { inputDefinitions, taskInputs } from './inputs.mjs';
import { automationOf, fileScope, folderOrigin, taskFolder, unchanged, visiblePlan, workspaceTasks } from './configuration.mjs';
import { firstFolder, isMulti } from '../workspace.mjs';
import { createTaskSystems } from './systems.mjs';
import { completeCustomExecution } from './terminals.mjs';
import { told } from './told.mjs';
import { limitOf, runToEnd } from './limits.mjs';
import { defaultTasks } from './defaults.mjs';
import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { PanelKind, RevealKind } from 'vs/workbench/contrib/tasks/common/tasks.js';
import { localProgressId } from '../ui-native.mjs';
import { end, isFine, matchTask, prepareGroup, preparePlans, runGroup, settled, share, stopGroup } from './dependencies.mjs';

// How long an extension may take to start or to list its tasks.
const PATIENCE = 5000;
const NEVER = 'task.problemMatchers.neverPrompt';
const MATCHER_HELP = 'https://code.visualstudio.com/docs/editor/tasks#_defining-a-problem-matcher';
const CONFIGURE = 'workbench.action.tasks.configureTaskRunner';
const RUN = 'Select the task to run';
/** What the lists of the groups say, and what they offer without a task. */
const groupTexts = {
  build: ['Select the build task to run', 'No build task to run found. Configure Build Task...', 'workbench.action.tasks.configureDefaultBuildTask'],
  test: ['Select the test task to run', 'No test task to run found. Configure Tasks...', 'workbench.action.tasks.configureDefaultTestTask'],
};
const fingerprint = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');

export function createTasks({ ext, menus, activate, resolveInputs, workspace, terminals, extensions, activeFile, diagnostics, isOpen,
  userFile, send, request, report, dispatch: run, setting, ownSetting, ui, openFile, showProblems,
  recent, isDirty, saveAll, isUnsaved, textOf, saveSetting, execute, authority, isProvided, files: allFiles, usualShell }) {
  const computer = isProvided ? forProvided(workspace) : authority === undefined ? here : thereAt(authority), files = taskFiles(allFiles);
  const api = { __proto__: ext.ExtHostTask, $onDidStartTask: ({ id, task }, ...about) =>
    ext.ExtHostTask.$onDidStartTask({ id, task: told(task, workspace) }, ...about) };
  const systems = createTaskSystems(api, workspace, menus, computer);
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
  const matchers = createProblemMatchers({ workspace, extensions, diagnostics, isOpen, warn, computer, files });
  const multi = () => isMulti(workspace);
  const numbered = number => workspace.folders.find(({ index }) => index === number);
  const detects = () => setting('task.autoDetect') === 'on';
  const verbose = text => { if (setting('task.verboseLogging')) emit({ op: 'log', level: 'info', text }); };
  const tell = taskEvents({ log: verbose, finished(task, ms) {
    if (isLong(ms, setting('task.notifyWindowOnTaskCompletion'))) emit({ op: 'finished', text: finishedText(task.name, ms) });
  } });
  const save = saving({ setting, isDirty, saveAll, ask: ui.modalMessage });
  const customizer = createCustomizer({ files, folderOf: task => taskFolder(task, workspace), setting, isDirty: isUnsaved, textOf, show: openFile });
  function sourceLabel(task, label) {
    const folder = multi() && taskFolder(task, workspace);
    return folder ? folder.name + ' · ' + label : label;
  }
  let disconnected = false;

  /** The tasks of the files as they are written there, without a start of an extension. */
  async function configuredTasks(say = warn) {
    await systems.ready();
    const jsonSupported = await systems.jsonSupported();
    const tasks = (await workspaceTasks(workspace, say, systems, userFile, computer, files))
      .filter(task => enabled(task.definition.type) && (jsonSupported || !task.execution));
    return tasks.filter(task => {
      if (!task.execution && !task.compound) task.definition = definitions.complete(task.definition);
      return task.definition;
    });
  }

  async function fetchTasks(filter, includeHidden = false, say) {
    const started = generation;
    const include = type => !filter?.type || type === filter.type;
    const isNamed = task => !!filter?.type && task.source.label === filter.type;
    let configured = await configuredTasks(say);
    const needed = configured.some(t => t.dependencies && include(t.definition.type)) ? () => true : include;
    configured = configured.filter(t => needed(t.definition.type));
    const types = new Set(['*', ...configured.map(t => t.definition.type)]);
    for (const type of definitions.kinds.keys()) if (needed(type) && enabled(type)) types.add(type);
    if (filter?.type && enabled(filter.type)) types.add(filter.type);
    await raceTimeout(Promise.all([...types].map(type => activate('onTaskType:' + type))), PATIENCE);
    const valid = Object.fromEntries([...types, ...providers.values()].filter(enabled).map(type => [type, true]));
    const given = [], collected = [];
    const asked = [...providers].filter(([, type]) => needed(type) && enabled(type) && detects()).map(async ([handle, type]) => {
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
        const { definition } = task;
        let resolved = given.find(other => means(task, other, folderOf));
        for (const [handle, type] of resolved ? [] : providers) {
          if (type === definition.type) resolved = await api.$resolveTask(handle, task).catch(error => definitions.tell(error.message));
          if (resolved) break;
        }
        if (resolved) {
          task = { ...customize(resolved, task), _id: resolved._id ?? fingerprint(resolved),
            [inputDefinitions]: task[inputDefinitions], [folderOrigin]: task[folderOrigin], [fileScope]: task[fileScope],
            [place]: { ...task[place], guess: undefined } };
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

  /** What goes on of a task, the oldest first: the runs that somebody started, and those that another task needs. */
  function runsOf(task) {
    const key = identity(task), found = [];
    for (const group of groups.values()) {
      for (const job of group.ordered) {
        const other = job.execution.task;
        if (job.isDone || job !== group.root && !job.outcome) continue;
        if (identity(other) === key && isDeepStrictEqual(other.definition, task.definition)) found.push({ group, job });
      }
    }
    return found;
  }

  /** A run of a task that has begun. Whoever needs the task can wait for this one. */
  const running = task => runsOf(task).findLast(({ job }) => job.outcome)?.job;

  // Reserve before opening any prompts. Identical labels from other folders
  // and provider definitions with different parameters are independent. Tells
  // if the task has a place, which can take the end of another run.
  async function reserve(group, folderToken) {
    const task = group.execution.task, limit = limitOf(task), started = generation;
    for (;;) {
      const runs = runsOf(task);
      if (runs.length < limit) {
        group.left = Promise.withResolvers();
        groups.set(group.run, group);
        return true;
      }
      if (folderToken) return false;
      emit({ op: 'reveal', run: runs.at(-1).group.run });
      const old = await runToEnd(task, runs, { request, send });
      if (!old || disconnected || started !== generation) return false;
      const { group: other, job } = old;
      repeating.delete(other.run);
      await end(other, job);
      // An extension can have a permission that it never used.
      if (other.approved && !other.started) release(other);
      await (job.outcome ?? other.left.promise);
      if (disconnected || started !== generation) return false;
    }
  }

  function release(group) {
    group.cancel?.dispose();
    groups.delete(group.run);
    group.left?.resolve();
    if (group.saved) {
      // Keep only what finds the task again, never an approval. Plans are
      // there if a task asks for the same again.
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

  /** The shell for tasks that don't name one. */
  async function shellOf(tasks) {
    const own = ownSetting(automationOf(computer.platform));
    if (!computer.far || own?.path || !tasks.some(({ execution }) => execution && !execution.customExecution && execution.process == null)) return own;
    const { path, args = [], env } = await usualShell();
    // As in VS Code, a task doesn't log in on a Mac.
    return { path, env, args: computer.platform === 'darwin' ? args.filter(arg => arg !== '-l') : args };
  }

  // Always bind the answer of the window to one immutable launch plan. It says
  // yes at once in a trusted folder, but tasks that start with the folder wait
  // for the user there.
  async function prepare(value, debug, folderToken, plans) {
    if (disconnected) throw new Error('The workbench has closed');
    const task = value.definition ? value : known.get(value.id) ?? aliases.get(value.id);
    if (!task) throw new Error('Task is no longer available. Refresh the task list.');
    const group = prepareGroup(task, catalogs.get(task), workspace, fingerprint, debug?.phase, text => warn(new Error(text)));
    try {
      checkAvailable(group);
      if (!await reserve(group, folderToken)) return;
      share(group, running);
      for (const job of group.ordered) job.earlier = plans?.get(planKey(job.execution.task));
      group.cancel = debug?.token.onCancellationRequested(() => stopGroup(group).catch(report));
      const file = computer.fileOf(debug ? debug.file : activeFile());
      const source = task => [folderToken ? 'Folder open' : debug?.phase, sourceLabel(task, task.source.extensionId ?? task.source.label)]
        .filter(Boolean).join(' · ');
      const folder = task => taskFolder(task, workspace)?.uri ?? firstFolder(workspace);
      const shell = await shellOf(group.ordered.map(({ execution }) => execution.task));
      const inputs = await taskInputs(group.ordered.filter(job => !job.earlier), task => ({
        run: group.run, name: task.name, source: source(task), cwd: computer.path(folder(task)), folderToken,
      }), (task, variables) => systems.resolveVariables(folder(task), variables), { isThere: computer.far, shell });
      if (!await resolveInputs(inputs.prompts, group.consent.token) || disconnected || group.cancelled) return;
      await preparePlans(group, workspace, file, matchers, inputs, systems, shell, computer);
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
        if (!group.reviews.length || !await unchanged(task[folderOrigin], files).catch(() => false)) {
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

  function begin(group) {
    if (!group?.approved || group.started || groups.get(group.run) !== group || disconnected) {
      throw new Error('Task execution was not approved');
    }
    group.started = true;
    const { execution: { task } } = group;
    recent.add(trace(task, labelOf(task)), historyLimit());
    previous = group.saved = rememberTask(task, discovered.has(task), group.run);
    if (task.runOptions?.reevaluateOnRerun === false) {
      previous.plans = new Map(group.reviews.map(step => [planKey(step.execution.task), step.plan]));
    }
    for (const step of group.ordered) {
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
      keep(pane, group);
      return pane;
    } };
    const own = event => emit({ ...event, run: group.run, ...(event.op === 'started' ? { repeatable: true } : {}) });
    group.done = runGroup(group, { api, emit: own, terminals: owned || terminals, tell, running, split }).finally(() => release(group));
    return group.done;
  }

  function keep(pane, group) {
    panes.set(pane.id, group.run);
    if (panes.size > 1024) panes.delete(panes.keys().next().value);
  }

  /** A task goes on after the one that needed it. From now on it is a run like any other. */
  function split(job) {
    const { execution } = job, { task } = execution, run = randomUUID();
    const group = { root: job, run, execution, ordered: [job], reviews: [job], ids: new Set([execution.id]), active: new Set([job]),
      approved: true, started: true, left: Promise.withResolvers(), stopped: Promise.withResolvers(), saved: rememberTask(task, discovered.has(task), run) };
    groups.set(run, group);
    if (job.terminal?.id != null) keep(job.terminal, group);
    job.emit = event => emit({ ...event, run });
    job.emit({ op: 'split', name: task.name, source: sourceLabel(task, task.source.extensionId ?? task.source.label) });
    group.done = job.outcome.then(({ code, error, cancelled }) => {
      group.active.delete(job);
      job.emit({ op: 'ended', code, error, cancelled: !!cancelled });
    }).finally(() => release(group));
  }

  // A plan is for one task as it was in its file.
  const planKey = task => identity(task) + fingerprint([task.definition, task.execution]);

  // Saved files can have changed the task. What somebody just chose for its
  // output stays, even if the file could not take it.
  async function launch(task, { plans, isSaved, then } = {}) {
    if (!isSaved && await save() && discovered.has(task)) {
      const saved = await refreshTask(rememberTask(task, true), fetchTasks);
      if (saved && then && !saved[taskMatchers]?.length) {
        saved[taskMatchers] = task[taskMatchers];
        saved.isBackground ||= task.isBackground;
      }
      task = saved ?? task;
    }
    const group = await prepare(task, undefined, undefined, plans);
    if (then) dispatch(then());
    if (group) dispatch(begin(group));
  }

  const historyLimit = () => Math.max(0, Math.trunc(setting('task.quickOpen.history') ?? 30));
  /** The name of a task in the lists. Those of extensions have their source before it. */
  const labelOf = task => task[place]?.label ?? task[place]?.guess ?? task.source.label + ': ' + task.name;

  /** What the lists say beside a task: where it comes from, if that isn't clear. */
  function describe(task) {
    const { scope } = task.source;
    if (task[place] && scope === TaskScope.Global) return 'User';
    if (task[place] && scope === TaskScope.Workspace) return basename(workspace.configuration.path);
    if (multi()) return taskFolder(task, workspace)?.name;
  }

  /** The order of the folders, and that of the names in each. */
  function compare(a, b) {
    const [first, second] = [a, b].map(task => taskFolder(task, workspace)?.index ?? (task[place] ? 0 : -1));
    if (first !== second) return first - second;
    return first < 0 ? 0 : labelOf(a).localeCompare(labelOf(b));
  }

  const picker = createTaskPicker({
    ui, recent, setting, limit: historyLimit, compare, labelOf, describe, configured: configuredTasks, isOwn: task => !!task[place],
    fetch: filter => fetchTasks(filter),
    kinds: () => detects() ? [...definitions.kinds.keys()].filter(enabled) : [],
    configure: row => dispatch(configureRow(row)),
    async enable(kind) {
      const answer = await ui.modalMessage('warn', `Task detection for ${kind} tasks causes files in any workspace you open to be run as code. `
        + `Enabling ${kind} task detection is a user setting and will apply to any workspace you open. \n\n Do you want to enable ${kind} task detection for all workspaces?`,
        undefined, [{ handle: 0, title: '&&Yes' }, { handle: 1, title: 'No', isCloseAffordance: true }]);
      if (answer !== 0) return false;
      await saveSetting(kind + '.autoDetect', 'on');
      await new Promise(resolve => setTimeout(resolve, 100));
      return true;
    },
  });

  /** The whole task for a row: the lists know some only from their file or from the last time. */
  async function resolve({ task, trace: known }) {
    const wanted = known ?? trace(task, labelOf(task)), at = task?.[place];
    // The list has already told what is wrong with the files.
    const say = error => warn(Object.assign(error, { quiet: true }));
    const candidates = (await fetchTasks({ type: wanted.type }, true, say)).filter(other => isSame(wanted, trace(other, labelOf(other))));
    const spot = at => at && [at.path, at.list, at.index];
    const found = candidates.find(other => isDeepStrictEqual(spot(other[place]), spot(at))) ?? candidates[0];
    if (!found) throw new Error(`There is no task provider registered for tasks of type "${wanted.type}".`);
    return found;
  }

  /** Shows a task in its file. One of an extension comes there first. */
  async function configureRow(row) {
    if (row.task?.[place]) return customizer.open(row.task);
    const task = row.task ?? await resolve(row);
    if (task[place]) return customizer.open(task);
    if (taskFolder(task, workspace)) await (await customizer.write(task, labelOf(task)))();
  }

  /** Runs what somebody chose, after the question about its output if nobody answered that before. */
  async function runChosen(task) {
    if (!asksForMatcher(task, setting(NEVER), workspace)) return launch(task);
    const start = generation, kind = task.definition.type;
    const { writes, never, learn } = await askForMatcher(kind, matchers.named(), ui.choose);
    if (disconnected || start !== generation) return;
    if (learn) return execute('vscode.open', [URI.parse(MATCHER_HELP)]);
    if (never) {
      const old = setting(NEVER);
      await saveSetting(NEVER, { ...typeof old === 'object' ? old : undefined, [never]: true });
    }
    if (!writes) return launch(task);
    const then = await customizer.write(task, labelOf(task), writes).catch(error => {
      send({ type: 'message', level: 'error', text: error.message });
      return async () => {};
    });
    const other = { ...task, [taskMatchers]: writes.problemMatcher, isBackground: writes.isBackground ?? task.isBackground };
    discovered.add(other);
    if (catalogs.has(task)) catalogs.set(other, catalogs.get(task));
    return launch(other, { then });
  }

  /** The task that a launch configuration names. The folder in front doesn't matter for a name of another one. */
  async function debugTask(ref, folderUri) {
    const tasks = await fetchTasks(undefined, true);
    // The user's own tasks are there for every launch configuration.
    const candidates = multi() ? tasks.filter(task => task.source.scope === TaskScope.Global || (folderUri
      ? taskFolder(task, workspace)?.uri.toString() === folderUri.toString()
      : task.source.scope === TaskScope.Workspace)) : tasks;
    const builds = ref === '${defaultBuildTask}' ? candidates.filter(task => task.group?._id === 'build') : [];
    if (builds.length) {
      const defaults = defaultTasks(builds, undefined, workspace, computer);
      if (defaults.length === 1) return defaults[0];
      const placeholder = 'Select the build task (there is no default build task defined)';
      return (await picker.pickFrom(defaults.length ? defaults : builds, { placeholder }))?.task;
    }
    const task = matchTask(candidates, ref);
    if (!task) throw new Error(typeof ref === 'string' ? `Could not find the task '${ref}'.` : 'Could not find the specified task.');
    return task;
  }

  // A debugger must wait for the whole reviewed graph, including process exit,
  // diagnostics and extension callbacks, or for the first round of a task that
  // watches files. Such a task goes on after the program.
  async function runDebugTask({ phase, ref, folderUri, file, token }) {
    const isOver = () => disconnected || token.isCancellationRequested, isBefore = phase === 'preLaunchTask';
    if (isOver()) return false;
    await save();
    try {
      const task = await debugTask(ref, folderUri);
      if (!task || isOver()) return false;
      return await runFor(task, { phase, file, token, isBefore }) && !isOver();
    } catch (error) {
      if (!isBefore) throw error;
      return !isOver() && await askUntold(error.message, token) && !isOver();
    }
  }

  async function runFor(task, { phase, file, token, isBefore }) {
    let job = running(task), group;
    // One that isn't busy has done all that a program can wait for.
    if (job && (task.compound || task.isBackground && !job.matcher?.watching)) return true;
    if (!job) {
      group = await prepare(task, { phase, file, token });
      if (!group) return false;
      dispatch(begin(group));
      job = group.root;
    }
    const waits = !isBefore || setting('debug.hideSlowPreLaunchWarning') === true ? undefined
      : slowTask(task.name, { progress: ui.services.MainThreadProgress, id: localProgressId(), request, source: new CancellationTokenSource() });
    const late = isBefore && task.isBackground ? untold(task.name, () => job.wasActive || job.children.length > 0) : undefined;
    slow = waits;
    let result;
    try {
      result = await raceCancellation(Promise.race([settled(job), waits?.answer, late?.answer].filter(Boolean)), token);
    } finally {
      waits?.dispose();
      late?.dispose();
      if (slow === waits) slow = undefined;
    }
    if (!isBefore) return true;
    if (!result || result.cancelled) return false;
    if (result.untold) return askUntold(result.untold, token);
    if (result.starts != null) {
      // The user does not want to wait. The task goes on beside the program.
      if (result.starts) return true;
      if (group) await stopGroup(group);
      if (result.configures) await configure(task);
      return false;
    }
    // Code - OSS trusts the exit code more than the messages.
    if (isFine(result) && !result.errors) return true;
    const errors = result.errors ?? (group?.reviews ?? [job]).reduce((sum, step) => sum + Number(step.hasErrors || step.state?.errors || 0), 0);
    return startsAnyway(task.name, { ...result, errors }, { mode: setting('debug.onTaskErrors'), ask: ui.modalMessage, showProblems, token,
      remember: () => saveSetting('debug.onTaskErrors', 'debugAnyway') });
  }

  const askUntold = (text, token) => startsUntold(text, { known: recent.starts, ask: ui.modalMessage, configure: () => execute(CONFIGURE, []), token });

  function configure(task) {
    const file = task.source.scope === TaskScope.Workspace && workspace.configuration;
    const folder = taskFolder(task, workspace)?.uri ?? firstFolder(workspace);
    return openFile(file || fileUri(tasksOf(folder))).catch(report);
  }

  // Look up the exact run before waiting for a picker. A stale click must
  // never target a newer launch with a matching name.
  async function select(action, filter, run) {
    const restart = action === 'restart';
    const matches = [...groups.values()].filter(group => (run == null || group.run === run)
      && (!restart || group.started) && matchesTask(group.execution.task, filter));
    if (!matches.length) {
      if (run == null && action !== 'show') send({ type: 'message', level: 'info',
        text: 'No matching task is running.' });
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
    if (!saved) {
      await save(true);
      return choose();
    }
    const key = running?.run ?? run ?? 'rerun';
    if (repeating.has(key)) return;
    const ticket = {};
    repeating.set(key, ticket);
    try {
      if (running) {
        await end(running);
        await running.done;
      }
      if (disconnected || repeating.get(key) !== ticket) return;
      await save(key === 'rerun');
      const task = await refreshTask(saved, fetchTasks);
      if (disconnected || repeating.get(key) !== ticket) return;
      if (!task) {
        send({ type: 'message', level: 'warn',
          text: 'Cannot uniquely identify “' + saved.name + '” in its original workspace folder. Choose a task again.' });
        return;
      }
      return launch(task, { plans: saved.plans, isSaved: true });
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
    if (group ? group.started : completed.has(run)) {
      return group ? restart(undefined, run) : repeat(undefined, run);
    }
    send({ type: 'message', level: 'info', text: 'The task of this terminal cannot run again. Choose it with Run Task.' });
  }

  async function stopTask(filter, run) {
    // A task that gets its value from this command has not begun, and goes on.
    if (filter === 'terminateAll') {
      await stopAll(false, group => group.started);
      return;
    }
    if (run != null) repeating.delete(run);
    const group = await select('stop', filter, run);
    if (!group) return;
    repeating.delete(group.run);
    await end(group);
  }

  function stopAll(force = false, isMeant) {
    if (!isMeant) generation++;
    repeating.clear();
    return Promise.all([...groups.values()].filter(isMeant ?? (() => true)).map(group => stopGroup(group, force)));
  }

  function restartAll() {
    return Promise.all([...groups.values()].filter(group => group.started && !group.cancelled)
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
          keyOf(fileUri(configPath)) !== origin.path && relative(origin.path, configPath) !== '') return false;
        return folder === null ? task.source.scope === TaskScope.Workspace :
          taskFolder(task, workspace) === numbered(folder);
      });
      if (!task || !await unchanged(task[folderOrigin], files).catch(() => false)) {
        warn(new Error('Folder-open task changed or is unavailable. Run Task to review it again.'));
        return;
      }
      if (disconnected || start !== generation) return;
      await save();
      if (disconnected || start !== generation) return;
      const group = await prepare(task, undefined, token);
      if (group && !disconnected && start === generation) dispatch(begin(group));
    } finally {
      if (!disconnected) emit({ op: 'folderReviewed', token });
    }
  }

  /** The same task for another folder. It has none if VS Code couldn't move it either. */
  function moved(task, cwd) {
    const { execution } = task;
    if (!execution || execution.customExecution) return;
    return { ...task, dependencies: undefined, execution: { ...execution, options: { ...execution.options, cwd } },
      // The panel stays as it is, and each worktree has its own run.
      presentationOptions: { ...task.presentationOptions, reveal: RevealKind.Never, panel: PanelKind.New },
      runOptions: { ...task.runOptions, instanceLimit: Infinity } };
  }

  // Somebody has made a worktree. Its tasks come one after the other, because each asks first.
  async function worktreeCreated({ path }) {
    const start = generation;
    for (const task of await fetchTasks()) {
      if (task.runOptions?.runOn !== 'worktreeCreated') continue;
      const own = moved(task, path);
      if (!own) emit({ op: 'log', level: 'warning', text: `Skipped task '${task.name}' because it could not be retargeted to worktree '${path}'.` });
      const group = own && await prepare(own).catch(warn);
      if (disconnected || start !== generation) return;
      if (group) dispatch(begin(group));
    }
  }

  // Discovery is opt-in. Return provider definitions, never the execution
  // object, and let the trusted native picker validate and review each edit.
  async function detect({ token, folder }) {
    const items = [];
    try {
      const requested = folder == null ? undefined : numbered(folder);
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
    const start = generation, isStale = () => disconnected || generation !== start;
    const [placeholder, label, configures] = groupTexts[group] ?? [RUN, 'Configure a Task', CONFIGURE];
    const fallback = { label, task: null, icon: group ? undefined : { id: 'plus' } };
    let available;
    if (!await systems.ready()) return send({ type: 'message', level: 'warn', text: 'Tasks need an extension host on the other computer, and none runs there.' });
    if (isStale()) return;
    if (group || filter || setting('task.quickOpen.showAll')) {
      available = (await fetchTasks()).filter(task => !group || task.group?._id === group);
      if (isStale()) return;
    }
    if (filter) {
      const exact = available.filter(task => matchesTask(task, filter));
      if (exact.length === 1) return launch(exact[0]);
      if (exact.length) available = exact;
      else {
        const type = typeof filter === 'object' ? filter.type : undefined, name = typeof filter === 'object' ? filter.task : filter;
        if (type) available = available.filter(task => task.definition.type === type);
        if (!setting('task.quickOpen.showAll')) return take(await picker.pick({ placeholder, fallback, type, name }));
        return take(await picker.pickFrom(available, { placeholder, fallback, name }));
      }
    }
    if (!available) return take(await picker.pick({ placeholder, fallback }));
    if (group) {
      const defaults = defaultTasks(available, computer.fileOf(activeFile()), workspace, computer);
      // launch always goes through review. Ambiguities retain the task picker.
      if (defaults.length === 1) return launch(defaults[0]);
      if (defaults.length) available = defaults;
      else if (!available.length && !groupTexts[group]) {
        return send({ type: 'message', level: 'info', text: 'No matching tasks. Add tasks to .vscode/tasks.json or load a task provider.' });
      }
    }
    return take(await picker.pickFrom(available, { placeholder, fallback }));

    async function take(row) {
      if (!row || isStale()) return;
      if (row.task === null) return execute(configures, []);
      const task = discovered.has(row.task) ? row.task : await resolve(row);
      if (!isStale()) return runChosen(task);
    }
  }

  return {
    /** Extensions that came later. */
    add(list) {
      definitions.add(list);
      matchers.add(list);
    },
    closed: matchers.closed, choose, runsNoneThere: systems.runsNone, runDebugTask, resolveVariables: systems.resolveVariables, computer,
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
      if (event.op === 'worktreeCreated') dispatch(worktreeCreated(event));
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
        await save();
        const group = await prepare(value);
        if (!group) throw new Error('Task run cancelled');
        // Require both the approved task and its unique launch handle.
        group.approvedKey = fingerprint(value);
        return group.execution;
      },
      $executeTask(value, run) {
        const key = fingerprint(value);
        // The extension host over there is VS Code's own and doesn't say which run it means. Equal ones are as good.
        const isTheirs = computer.far && run === undefined;
        const group = isTheirs ? [...groups.values()].find(({ approvedKey }) => approvedKey === key) : groups.get(run);
        if (!group || group.approvedKey !== key) throw new Error('Task execution was not approved');
        group.approvedKey = undefined;
        // It knows its callback by the task, and ours by the run.
        if (!isTheirs) group.root.callback = undefined;
        dispatch(begin(group));
        return group.execution;
      },
      $terminateTask(id) {
        for (const group of groups.values()) {
          if (!group.ids.has(id)) continue;
          repeating.delete(group.run);
          return end(group, group.ordered.find(job => job.execution.id === id));
        }
      },
    },
  };
}
