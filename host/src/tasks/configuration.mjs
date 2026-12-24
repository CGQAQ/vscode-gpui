import { createHash } from 'node:crypto';
import { constants } from 'node:fs';
import { open, readFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname, extname, join, relative, resolve, sep } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { URI } from 'vs/base/common/uri.js';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { configured } from './definitions.mjs';
import { inputDefinitions } from './inputs.mjs';
import { commandLine, promptLine, shellName, word } from './quoting.mjs';
import { containingFolder, firstFolder, namedFolder } from '../workspace.mjs';

const platforms = { darwin: 'osx', linux: 'linux', win32: 'windows' };
const generic = new Set([
  'label', 'detail', 'group', 'options', 'presentation', 'problemMatcher', 'runOptions',
  'isBackground', 'dependsOn', 'dependsOrder', 'windows', 'linux', 'osx', 'hide', 'icon', 'promptOnClose', 'inAgents',
]);
const list = value => value == null ? [] : Array.isArray(value) ? value : [value];

// Private provenance, never accepted from a task provider or execution DTO.
export const folderOrigin = Symbol('Folder-open configuration');
const digest = data => createHash('sha256').update(data).digest('hex');

// Recheck the reviewed file after any asynchronous prompts. Do not block on
// a device or a FIFO substituted for a regular .vscode/tasks.json.
export async function unchanged(origin) {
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
export async function workspaceTasks(workspace, warn, systems, userFile) {
  const sources = workspace.folders.filter(folder => folder.uri.scheme === 'file').map(folder => ({
    path: join(folder.uri.fsPath, '.vscode', 'tasks.json'),
    label: '.vscode/tasks.json', scope: folder.uri, folder: workspace.folders.indexOf(folder),
  }));
  const file = workspace.configuration?.scheme === 'file' && workspace.configuration.fsPath;
  if (file) sources.push({ path: file, label: basename(file), scope: TaskScope.Workspace, folder: null });
  if (userFile) sources.push({ path: userFile, label: 'User', scope: TaskScope.Global, folder: null });
  const tasks = [];
  for (const { path, folder, ...source } of sources) {
    try {
      const text = await readFile(path, 'utf8');
      const errors = [];
      const data = parse(text.replace(/^\uFEFF/, ''), errors, { allowTrailingComma: true });
      if (errors.length) throw new Error('Invalid JSONC');
      const config = source.scope === TaskScope.Workspace ? data?.tasks : data;
      if (config == null && source.scope === TaskScope.Workspace) continue;
      const platform = systems.platform(typeof source.scope === 'number' ? undefined : source.scope);
      const read = configuredTasks(config, source, platforms[platform] ?? platforms[process.platform],
        problem => warn(new Error(path + ': ' + problem)));
      let hash;
      for (const task of read) {
        if (/^folderopen$/i.test(task.runOptions.runOn) && source.scope !== TaskScope.Global) {
          hash ??= digest(text);
          task[folderOrigin] = { folder, path, digest: hash, index: task.index };
        }
        delete task.index;
        tasks.push(task);
      }
    } catch (error) {
      // One malformed tasks file must not hide tasks in the other folders.
      if (error.code !== 'ENOENT') warn(new Error(path + ': ' + error.message));
    }
  }
  return tasks;
}

const isObject = value => !!value && typeof value === 'object' && !Array.isArray(value);

/** Options of a command, with others that come first. Those of the environment and the shell add up. */
function mergeOptions(options, other) {
  if (!isObject(other)) return options;
  if (!isObject(options)) return other;
  const merged = { ...options, ...other };
  for (const key of ['env', 'shell']) {
    if (isObject(options[key]) && isObject(other[key])) merged[key] = { ...options[key], ...other[key] };
  }
  return merged;
}

/** A task or a file with what it says about one system. */
function onSystem(item, platform) {
  const own = item?.[platform];
  if (!isObject(own)) return { ...item };
  return { ...item, ...own, options: mergeOptions(item.options, own.options),
    presentation: isObject(own.presentation) ? { ...item.presentation, ...own.presentation } : item.presentation };
}

const groups = new Set(['clean', 'build', 'rebuild', 'test']);
function groupOf(group) {
  const id = group?.kind ?? group;
  return groups.has(id) ? { _id: id, isDefault: group.isDefault ?? false } : undefined;
}

/** What icon.id and icon.color of a task give to its terminal. */
function iconOf({ icon }) {
  if (!isObject(icon)) return;
  const { id, color } = icon;
  return { id: typeof id === 'string' && id ? id : undefined, color: typeof color === 'string' && color ? color : undefined };
}

// Tasks with these names are in the groups without being told.
function nameGroups(tasks) {
  for (const id of ['build', 'test']) {
    const task = tasks.find(task => task.name === id && ['shell', 'process'].includes(task.definition.type));
    if (task && !task.group && !task.ungrouped) task.group = { _id: id, isDefault: false };
  }
  for (const task of tasks) delete task.ungrouped;
  return tasks;
}

/** What a file says about the start of a task of an extension, if there is something. */
function shellOptions({ shell, env, ...options }) {
  if (Object.keys(env ?? {}).length) options.env = env;
  if (shell?.executable) Object.assign(options, { executable: shell.executable, shellArgs: shell.args });
  return Object.keys(options).length ? options : undefined;
}

function configuredTasks(config, source, platform, problem) {
  if (!Array.isArray(config?.tasks)) throw new Error('Expected a tasks array');
  if (config.version === '0.1.0') throw new Error('Only tasks.json version 2.0.0 is supported');
  const defaults = onSystem(config, platform);
  const inputs = defaults.inputs;
  return nameGroups(defaults.tasks.map(task => onSystem(task, platform)).map((task, index) => {
    const { group, type = 'process', label, detail, isBackground } = task;
    const builtIn = type === 'shell' || type === 'process';
    const definition = builtIn ? { type, task: label } :
      Object.fromEntries(Object.entries(task).filter(([key]) => !generic.has(key)));
    const options = { ...mergeOptions(defaults.options, task.options) };
    const matcher = task.problemMatcher ?? defaults.problemMatcher;
    const matches = list(matcher).filter(m => typeof m === 'string');
    const dto = {
      definition, name: String(label || task.task || task.script || type),
      source, [inputDefinitions]: inputs, index,
      group: groupOf(group),
      isBackground, detail, problemMatchers: matches,
      runOptions: { ...defaults.runOptions, ...task.runOptions },
      presentationOptions: defaults.presentation ? { ...defaults.presentation, ...task.presentation } : task.presentation,
    };
    if (group === 'none') dto.ungrouped = true;
    const icon = iconOf(task);
    if (icon) dto.icon = icon;
    // Only matcher names belong in the upstream Task API's string array.
    if (matcher != null) dto.configuredMatchers = list(matcher);
    if (task.hide) dto.hidden = true;
    if (!builtIn) dto[configured] = { options: shellOptions(options), named: !!label };
    if (list(task.dependsOn).length) {
      dto.dependencies = list(task.dependsOn);
      dto.order = task.dependsOrder ?? 'parallel';
      if (builtIn && task.command == null) {
        dto.compound = true;
        return dto;
      }
    }
    if (builtIn) {
      // The file can have a command for all tasks that have none.
      const command = word(task.command ?? defaults.command);
      if (command === undefined) {
        problem(`Error: the task '${dto.name}' neither specifies a command nor a dependsOn property. The task will be ignored. Its definition is:\n${JSON.stringify(defaults.tasks[index], undefined, 4)}`);
        return;
      }
      const args = [];
      for (const arg of [...task.command == null ? list(defaults.args) : [], ...list(task.args)]) {
        const value = word(arg);
        if (value !== undefined) args.push(value);
        else problem('Error: command argument must either be a string or a quoted string. Provided value is:\n' + JSON.stringify(arg, undefined, 4));
      }
      if (type === 'process') dto.execution = { process: command.value ?? command, args: args.map(arg => arg.value ?? arg), options };
      else {
        options.executable = options.shell?.executable;
        options.shellArgs = options.shell?.args;
        dto.execution = args.length || typeof command !== 'string' ? { command, args, options } : { commandLine: command, options };
      }
    }
    return dto;
  }).filter(Boolean));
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
    if (!file) throw new Error(`Variable ${variable} can not be resolved. Please open an editor.`);
    if (key.startsWith('fileWorkspaceFolder')) throw new Error(`Variable ${variable}: can not find workspace folder of '${basename(file)}'.`);
  }
  if (/^(workspaceFolder|workspaceRoot|workspaceFolderBasename|workspaceRootFolderName|cwd|relativeFile(Dirname)?)$/.test(key)) {
    throw new Error(`Variable ${key} can not be resolved${several
      ? " in a multi folder workspace. Scope this variable using ':' and a workspace folder name." : '. Please open a folder.'}`);
  }
  if (key === 'env:') throw new Error(`Variable ${variable} can not be resolved because no environment variable name is given.`);
  return variable;
}

function substitutions(layout, workspace, file, inputs, lenient) {
  const folder = layout.folders.length ? workspace : undefined;
  const variables = {
    workspaceFolder: folder, workspaceRoot: folder, workspaceFolderBasename: folder && basename(folder),
    userHome: homedir(), pathSeparator: sep, '/': sep, file,
    fileWorkspaceFolder: file && containingFolder(layout.folders, file)?.uri.fsPath,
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
        const path = namedFolder(layout, scoped[2]);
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
export const automation = 'terminal.integrated.automationProfile.'
  + ({ win32: 'windows', darwin: 'osx' }[process.platform] ?? 'linux');

/** What people see of a plan. It has no passwords. */
export function visiblePlan(plan) {
  while (plan.shown) plan = plan.shown;
  return plan;
}

/** What runs for a task. `shown` has the same without passwords, if there are any. */
export function plan(task, layout, file, inputs, shell, shown) {
  if (shown) return { ...plan(task, layout, file, inputs, shell), shown: plan(task, layout, file, shown, shell) };
  const folder = taskFolder(task, layout);
  if (!folder && task.source.scope?.scheme) throw new Error('Unknown workspace folder for task ' + task.name);
  // Workspace and global tasks use the first root unless options.cwd overrides it.
  const workspace = (folder?.uri ?? firstFolder(layout)).fsPath;
  const execution = task.execution;
  if (execution?.customExecution) {
    // The callback gets the definition with values. What nobody knows stays.
    const sub = substitutions(layout, workspace, file, inputs, true);
    const fill = value => typeof value === 'string' ? sub(value) : Array.isArray(value) ? value.map(fill)
      : value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([key, item]) => [key, fill(item)])) : value;
    return { custom: true, cwd: workspace, keys: [], definition: fill(task.definition) };
  }
  if (!execution) throw new Error('No task provider resolved ' + task.name);
  const sub = substitutions(layout, workspace, file, inputs);
  const { options = {} } = execution;
  const cwd = options.cwd == null ? workspace : resolve(workspace, sub(options.cwd));
  const own = execution.process == null && !options.executable && typeof shell?.path === 'string' && shell.path ? shell : {};
  const env = { ...process.env };
  const changes = { ...own.env, ...options.env };
  const keys = Object.keys(changes);
  for (const key of keys) {
    const value = changes[key];
    if (value === null) delete env[key];
    else env[key] = sub(value);
  }
  let executable;
  let args;
  if (execution.process != null) {
    executable = sub(execution.process);
    args = (execution.args ?? []).map(sub);
  } else {
    executable = sub(options.executable || own.path || (process.platform === 'win32' ? 'powershell.exe' : process.env.SHELL || '/bin/sh'));
    const kind = shellName(executable), powershell = ['powershell', 'pwsh'].includes(kind), prompt = kind === 'cmd';
    const usual = own.path ? own.args ?? [] : powershell ? ['-NoProfile', '-NonInteractive'] : [];
    const defaults = [...usual, ...powershell ? ['-Command'] : prompt ? ['/d', '/c'] : ['-c']];
    const line = commandLine(execution, sub, executable, options.shell?.quoting);
    if (!line.trim()) throw new Error('The task command is empty');
    const flags = (options.shellArgs ?? defaults).map(sub);
    args = [...flags, line];
    // Quotes in an argument reach the Command Prompt with a backslash. From a variable they come as they are.
    if (prompt && line.includes('"') && /^\/[ck]$/i.test(flags.at(-1))) {
      env[PROMPT_LINE] = promptLine(line, env);
      return { executable, args: [...flags, '%' + PROMPT_LINE + '%'], cwd, env, keys: [...keys, PROMPT_LINE], shown: { executable, args, cwd, keys } };
    }
  }
  if (!executable) throw new Error('The task executable is empty');
  return { executable, args, cwd, env, keys };
}
