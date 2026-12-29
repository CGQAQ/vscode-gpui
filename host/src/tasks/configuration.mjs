import { createHash } from 'node:crypto';
import { constants } from 'node:fs';
import { open } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { Platform } from 'vs/base/common/platform.js';
import { URI } from 'vs/base/common/uri.js';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { parse as parseTasks, TaskConfigSource } from 'vs/workbench/contrib/tasks/common/taskConfiguration.js';
import { RunOnOptions, RuntimeType, TaskGroup } from 'vs/workbench/contrib/tasks/common/tasks.js';
import { fileKey, fileUri, keyOf } from '../texts.mjs';
import { say } from '../words.mjs';
import { folderAround, here, isLocal, tasksOf } from './computer.mjs';
import { place } from './customize.mjs';
import { configured } from './definitions.mjs';
import { inputDefinitions } from './inputs.mjs';
import { Reporter, taskIssues, taskMatchers } from './matchers.mjs';
import { commandLine, promptLine, shellName } from './quoting.mjs';
import { firstFolder, namedFolder } from '../workspace.mjs';

const platforms = { darwin: { name: 'osx', system: Platform.Mac }, linux: { name: 'linux', system: Platform.Linux }, win32: { name: 'windows', system: Platform.Windows } };
const generic = new Set([
  'label', 'taskName', 'identifier', 'detail', 'group', 'options', 'presentation', 'problemMatcher', 'runOptions',
  'isBackground', 'dependsOn', 'dependsOrder', 'windows', 'linux', 'osx', 'hide', 'icon', 'promptOnClose', 'inAgents',
]);
const list = value => value == null ? [] : Array.isArray(value) ? value : [value];

// Private provenance, never accepted from a task provider or execution DTO.
export const folderOrigin = Symbol('Folder-open configuration');
/** The folder of the file that a task is in, or what else the file is for. */
export const fileScope = Symbol('fileScope');
const digest = data => createHash('sha256').update(data).digest('hex');

// Recheck the reviewed file after any asynchronous prompts. Do not block on
// a device or a FIFO substituted for a regular .vscode/tasks.json.
export async function unchanged(origin, files) {
  if (!isLocal(origin.path)) return digest(await files.read(origin.path) ?? '') === origin.digest;
  const file = await open(origin.path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const stat = await file.stat();
    if (!stat.isFile() || stat.size > 2 * 1024 * 1024) return false;
    return digest(await file.readFile()) === origin.digest;
  } finally {
    await file.close();
  }
}

// Parsing alone must never schedule work. A native user selection is required.
// The user's own tasks go with every workspace, and never start on their own.
export async function workspaceTasks(workspace, warn, systems, userFile, computer, files) {
  const sources = workspace.folders.filter(folder => computer.has(folder.uri)).map(folder => ({
    path: tasksOf(folder.uri),
    label: '.vscode/tasks.json', scope: folder.uri, folder: folder.index,
  }));
  const file = workspace.configuration && fileKey(workspace.configuration);
  if (file) sources.push({ path: file, label: basename(workspace.configuration.path), scope: TaskScope.Workspace, folder: null });
  if (userFile) sources.push({ path: userFile, label: say('User'), scope: TaskScope.Global, folder: null });
  const tasks = [];
  for (const { path, folder, ...source } of sources) {
    const shown = path === userFile ? path : computer.fileOf(path) ?? path;
    try {
      const text = await files.read(path);
      // One malformed tasks file must not hide tasks in the other folders.
      if (text === undefined) continue;
      const errors = [];
      const data = parse(text.replace(/^\uFEFF/, ''), errors, { allowTrailingComma: true });
      if (errors.length) throw new Error('Invalid JSONC');
      const config = source.scope === TaskScope.Workspace ? data?.tasks : data;
      if (config == null && source.scope === TaskScope.Workspace) continue;
      const platform = systems.platform(typeof source.scope === 'number' ? undefined : source.scope);
      const root = typeof source.scope === 'number' ? firstFolder(workspace) : source.scope;
      const above = source.scope === TaskScope.Workspace ? ['tasks'] : [];
      const read = configuredTasks(config, source, root, platforms[platform] ?? platforms[process.platform],
        error => warn(Object.assign(error, { message: shown + ': ' + error.message })));
      let hash;
      for (const task of read) {
        if (task.runOptions.runOn === 'folderOpen' && source.scope !== TaskScope.Global) {
          hash ??= digest(text);
          task[folderOrigin] = { folder, path, digest: hash, index: task.index };
        }
        Object.assign(task[place], { path, list: [...above, ...task[place].list] });
        delete task.index;
        tasks.push(task);
      }
    } catch (error) {
      warn(new Error(shown + ': ' + error.message));
    }
  }
  return tasks;
}

// Which tasks can run is decided later, the parser takes them all.
const keys = { contextMatchesRules: () => true, getContext: () => ({ getValue: () => true }) };
const filled = value => Object.fromEntries(Object.entries(value ?? {}).filter(([, item]) => item !== undefined));
const without = (value, keys) => Object.fromEntries(Object.entries(value).filter(([key]) => !keys.has(key)));
const plain = word => word?.value ?? word;

/** What starts a task without somebody who picks it. */
const starts = { [RunOnOptions.folderOpen]: 'folderOpen', [RunOnOptions.worktreeCreated]: 'worktreeCreated' };

/** What the parser made of one task. */
function converted(task, element, source, inputs, platform) {
  const { configurationProperties: properties, command, runOptions, configures } = task;
  const { group, icon, dependsOn, dependsOrder, detail, isBackground, hide } = properties;
  const name = configures ? task._label : properties.name, isShell = command?.runtime === RuntimeType.Shell;
  const { shell, ...options } = (configures ? properties.options : command?.options) ?? {};
  if (options.cwd === '${workspaceFolder}') delete options.cwd;
  const dto = {
    definition: configures ? without(element, generic) : { type: isShell ? 'shell' : 'process', task: name },
    name, source, [inputDefinitions]: inputs, [fileScope]: source.scope, group: group && { _id: group._id, isDefault: group.isDefault }, isBackground, detail,
    // Only matcher names belong in the upstream Task API's string array.
    problemMatchers: list(element[platform]?.problemMatcher ?? element.problemMatcher).filter(matcher => typeof matcher === 'string'),
    runOptions: { ...runOptions, runOn: starts[runOptions.runOn] ?? 'default' },
    presentationOptions: filled(configures ? properties.presentation : command?.presentation),
  };
  if (icon) dto.icon = { id: icon.id || undefined, color: icon.color || undefined };
  if (properties.problemMatchers) dto[taskMatchers] = properties.problemMatchers;
  if (task.taskLoadMessages) dto[taskIssues] = task.taskLoadMessages;
  if (hide) dto.hidden = true;
  if (dependsOn?.length) {
    dto.dependencies = dependsOn.map(({ task }) => typeof task === 'string' ? task : without(task, new Set(['_key'])));
    dto.order = dependsOrder;
  }
  Object.assign(options, shell && filled({ executable: shell.executable, shellArgs: shell.args }));
  if (configures) {
    dto[configured] = { options: Object.keys(filled(options)).length ? options : undefined, named: !!properties.name };
    return dto;
  }
  if (command?.name === undefined) {
    dto.compound = true;
    return dto;
  }
  if (shell) options.shell = shell;
  dto.execution = !isShell ? { process: plain(command.name), args: command.args.map(plain), options }
    : command.args.length || typeof command.name !== 'string' ? { command: command.name, args: command.args, options } : { commandLine: command.name, options };
  return dto;
}

/** VS Code's name in its list for a task that its own file doesn't name. */
const guessed = ({ _label, configures }) => _label || [configures.type, ...Object.values(without(configures, new Set(['type', '_key'])))].join(': ');

function configuredTasks(config, source, folder, { name, system }, problem) {
  if (config?.version === '0.1.0') throw new Error('Tasks of the version 0.1.0 are ignored. Use the version 2.0.0');
  const { custom, configured } = parseTasks({ uri: folder }, undefined, system, config ?? {}, new Reporter(problem), TaskConfigSource.TasksJson, keys);
  return [...custom, ...configured].map(task => {
    const { hasDefinedMatchers, configurationProperties: { name: label, group }, _source: { config: { index, element } } } = task;
    const isIn = file => file?.tasks?.[index] === element, isUsual = isIn(config);
    const list = isUsual ? ['tasks'] : isIn(config[name]) ? [name, 'tasks'] : [];
    const at = { list, index: list.length ? index : undefined, label: label || undefined, guess: label ? undefined : guessed(task),
      isGuessedBuild: group === TaskGroup.Build, hasMatcher: element.problemMatcher !== undefined || hasDefinedMatchers };
    // Those that are only for one system come last, or the command of a file without tasks.
    return Object.assign(converted(task, element, source, config[name]?.inputs ?? config.inputs, name), { index: isUsual ? index : config.tasks?.length ?? 0, [place]: at });
  }).sort((one, other) => one.index - other.index);
}

export function taskFolder(task, workspace) {
  const scope = task.source.scope;
  if (typeof scope === 'number' || !scope) return;
  const uri = URI.revive(scope);
  return workspace.folders.find(folder => folder.uri.toString() === uri.toString());
}

const program = process.env.CODE_GPUI_EXECUTABLE;
export const programPaths = { execPath: program, execInstallFolder: program && dirname(program) };

/** A variable without a value. A shell can know one with another name, so that stays as it is. */
export function unresolved(key, file, several) {
  const variable = '${' + key + '}';
  if (/^(relativeFile(Dirname)?|file(WorkspaceFolder(Basename)?|Dirname(Basename)?|Extname|Basename(NoExtension)?)?)$/.test(key)) {
    if (!file) throw new Error(say`Variable ${variable} can not be resolved. Please open an editor.`);
    if (key.startsWith('fileWorkspaceFolder')) throw new Error(say`Variable ${variable}: can not find workspace folder of '${basename(file)}'.`);
  }
  if (/^(workspaceFolder|workspaceRoot|workspaceFolderBasename|workspaceRootFolderName|cwd|relativeFile(Dirname)?)$/.test(key)) {
    throw new Error(`Variable ${key} can not be resolved${several
      ? " in a multi folder workspace. Scope this variable using ':' and a workspace folder name." : '. Please open a folder.'}`);
  }
  if (key === 'env:') throw new Error(say`Variable ${variable} can not be resolved because no environment variable name is given.`);
  return variable;
}

function substitutions(layout, workspace, file, inputs, lenient, computer) {
  // Only an extension host over there knows its variables, and it has told all of them.
  if (computer.far) return value => {
    if (typeof value !== 'string') throw new Error('Expected a string in the command, arguments or environment');
    return value.replace(/\$\{([^}]+)\}/g, (all, key) => inputs?.get(key) ?? (lenient ? all : unresolved(key)));
  };
  const { basename, dirname, extname, relative, sep } = computer.paths;
  const folder = layout.folders.length ? workspace : undefined, around = file && folderAround(layout, file, computer);
  const variables = {
    workspaceFolder: folder, workspaceRoot: folder, workspaceFolderBasename: folder && basename(folder),
    userHome: homedir(), pathSeparator: sep, '/': sep, file,
    fileWorkspaceFolder: around && computer.path(around.uri),
    relativeFile: file && (folder ? relative(folder, file) : file), fileDirname: file && dirname(file),
    fileBasename: file && basename(file), fileExtname: file && extname(file),
    fileBasenameNoExtension: file && basename(file, extname(file)),
    ...programPaths,
  };
  return value => {
    if (typeof value !== 'string') throw new Error('Expected a string in the command, arguments or environment');
    return value.replace(/\$\{([^}]+)\}/g, (_, key) => {
      if (inputs?.has(key)) return inputs.get(key);
      if (key.startsWith('env:')) return process.env[key.slice(4)] ?? '';
      const scoped = /^(workspaceFolder|workspaceRoot|workspaceFolderBasename):(.+)$/.exec(key);
      if (scoped) {
        const path = namedFolder(layout, scoped[2], computer.path);
        return scoped[1] === 'workspaceFolderBasename' ? basename(path) : path;
      }
      if (Object.hasOwn(variables, key) && variables[key] != null) return variables[key];
      return lenient ? _ : unresolved(key, file);
    });
  };
}

const PROMPT_LINE = 'CODE_GPUI_TASK_LINE';

// The shell for tasks that don't name one, from the settings of the person.
// Those of a workspace could start anything.
export const automationOf = platform => 'terminal.integrated.automationProfile.' + ({ win32: 'windows', darwin: 'osx' }[platform] ?? 'linux');
export const automation = automationOf(process.platform);

/** What people see of a plan. It has no passwords. */
export function visiblePlan(plan) {
  while (plan.shown) plan = plan.shown;
  return plan;
}

/** The words that make a shell run a command and end. */
function commandFlags(kind) {
  if (['powershell', 'pwsh'].includes(kind)) return ['-Command'];
  // Without a shell over there, a line with several words is no program.
  if (kind === 'wsl') return ['-e', 'sh', '-c'];
  if (kind === 'cmd') return ['/d', '/c'];
  return ['-c'];
}

/** As in VS Code, a word that is there stays the only one, unless something for it follows. */
function withFlags(args, flags) {
  const missing = flags.filter(flag => args.every((arg, index) => arg.toLowerCase() !== flag.toLowerCase()
    || index + 1 < args.length && !args.slice(index + 1).every(next => next.startsWith('-'))));
  return [...args, ...missing];
}

/** What runs for a task. `shown` has the same without passwords, if there are any. */
export function plan(task, layout, file, inputs, shell, shown, computer = here) {
  if (shown) return { ...plan(task, layout, file, inputs, shell, undefined, computer), shown: plan(task, layout, file, shown, shell, undefined, computer) };
  const folder = taskFolder(task, layout);
  if (!folder && task.source.scope?.scheme) throw new Error('Unknown workspace folder for task ' + task.name);
  // Workspace and global tasks use the first root unless options.cwd overrides it.
  const workspace = computer.path(folder?.uri ?? firstFolder(layout)), { far, platform } = computer;
  const execution = task.execution;
  if (execution?.customExecution) {
    // The callback gets the definition with values. What nobody knows stays.
    const sub = substitutions(layout, workspace, file, inputs, true, computer);
    const fill = value => typeof value === 'string' ? sub(value) : Array.isArray(value) ? value.map(fill)
      : value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([key, item]) => [key, fill(item)])) : value;
    return { far, custom: true, cwd: workspace, keys: [], definition: fill(task.definition) };
  }
  if (!execution) throw new Error('No task provider resolved ' + task.name);
  const sub = substitutions(layout, workspace, file, inputs, false, computer);
  const { options = {} } = execution;
  const cwd = options.cwd == null ? workspace : computer.paths.resolve(workspace, sub(options.cwd));
  const own = execution.process == null && !options.executable && typeof shell?.path === 'string' && shell.path ? shell : {};
  // The variables of this computer stay here.
  const env = far ? {} : { ...process.env };
  const changes = { ...own.env, ...options.env };
  const keys = Object.keys(changes);
  for (const key of keys) {
    const value = changes[key];
    if (value === null) delete env[key];
    else env[key] = sub(value);
  }
  let executable;
  let args;
  let whole;
  if (execution.process != null) {
    executable = sub(execution.process);
    args = (execution.args ?? []).map(sub);
  } else {
    const usual = far ? undefined : platform === 'win32' ? 'powershell.exe' : process.env.SHELL || '/bin/sh';
    executable = sub(options.executable || own.path || usual);
    const kind = shellName(executable, computer.paths), powershell = ['powershell', 'pwsh'].includes(kind), prompt = kind === 'cmd';
    if (prompt && /^[\\/]{2}[^\\/]/.test(cwd)) throw new Error(say("Can't execute a shell command on an UNC drive using cmd.exe."));
    const first = own.path ? own.args ?? [] : powershell ? ['-NoProfile', '-NonInteractive'] : [];
    const line = commandLine(execution, sub, executable, options.shell?.quoting ?? options.shellQuoting, computer);
    if (!line.trim()) throw new Error('The task command is empty');
    // A shell of the task's own gets just its words, if it has any.
    const words = options.executable && options.shellArgs || withFlags(options.shellArgs ?? first, commandFlags(kind));
    const flags = words.map(sub);
    args = [...flags, line];
    // Quotes in an argument reach the Command Prompt with a backslash. From a variable they come as they are.
    if (prompt && line.includes('"') && far) {
      // Over there the whole line can go as it is. The Command Prompt takes the outer quotes away.
      whole = [...flags, `"${line}"`].join(' ');
    } else if (prompt && line.includes('"') && /^\/[ck]$/i.test(flags.at(-1))) {
      env[PROMPT_LINE] = promptLine(line, env);
      return { executable, args: [...flags, '%' + PROMPT_LINE + '%'], cwd, env, keys: [...keys, PROMPT_LINE], shown: { executable, args, cwd, keys } };
    }
  }
  if (!executable) throw new Error('The task executable is empty');
  return { executable, args: whole === undefined ? args : [whole], line: whole !== undefined, cwd, env, keys, far };
}
