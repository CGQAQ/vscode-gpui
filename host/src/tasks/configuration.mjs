import { createHash } from 'node:crypto';
import { constants } from 'node:fs';
import { open, readFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname, extname, join, relative, resolve, sep } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { URI } from 'vs/base/common/uri.js';
import { TaskScope } from 'vs/workbench/api/common/extHostTypes.js';
import { inputDefinitions } from './inputs.mjs';
import { containingFolder, firstFolder, namedFolder } from '../workspace.mjs';

const platforms = { darwin: 'osx', linux: 'linux', win32: 'windows' };
const generic = new Set([
  'label', 'detail', 'group', 'options', 'presentation', 'problemMatcher', 'runOptions',
  'isBackground', 'dependsOn', 'dependsOrder', 'windows', 'linux', 'osx', 'hide',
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
      const configured = configuredTasks(config, source, platforms[platform] ?? platforms[process.platform]);
      let hash;
      for (const [index, task] of configured.entries()) {
        if (task.runOptions.runOn === 'folderOpen' && source.scope !== TaskScope.Global) {
          hash ??= digest(text);
          task[folderOrigin] = { folder, path, digest: hash, index };
        }
        tasks.push(task);
      }
    } catch (error) {
      // One malformed tasks file must not hide tasks in the other folders.
      if (error.code !== 'ENOENT') warn(new Error(path + ': ' + error.message));
    }
  }
  return tasks;
}

function configuredTasks(config, source, platform) {
  if (!Array.isArray(config?.tasks)) throw new Error('Expected a tasks array');
  if (config.version && config.version !== '2.0.0') throw new Error('Only tasks.json version 2.0.0 is supported');
  const override = item => ({ ...item, ...item?.[platform] });
  const defaults = override(config);
  const inputs = defaults.inputs ?? [];
  return defaults.tasks.map(override).map(task => {
    const { group, type = 'shell', label, detail, isBackground } = task;
    const builtIn = type === 'shell' || type === 'process';
    const definition = builtIn ? { type, task: label } :
      Object.fromEntries(Object.entries(task).filter(([key]) => !generic.has(key)));
    const options = { ...defaults.options, ...task.options,
      env: { ...defaults.options?.env, ...task.options?.env } };
    const matcher = task.problemMatcher ?? defaults.problemMatcher;
    const matches = list(matcher).filter(m => typeof m === 'string');
    const dto = {
      definition, name: String(label || task.task || task.script || type),
      source, [inputDefinitions]: inputs,
      group: group && { _id: group.kind ?? group, isDefault: group.isDefault },
      isBackground, detail, problemMatchers: matches,
      runOptions: { ...defaults.runOptions, ...task.runOptions },
      presentationOptions: defaults.presentation ? { ...defaults.presentation, ...task.presentation } : task.presentation,
    };
    // Only matcher names belong in the upstream Task API's string array.
    if (matcher != null) dto.configuredMatchers = list(matcher);
    if (task.hide) dto.hidden = true;
    if (list(task.dependsOn).length) {
      dto.dependencies = list(task.dependsOn);
      dto.order = task.dependsOrder ?? 'parallel';
      if (builtIn && task.command == null) {
        dto.compound = true;
        return dto;
      }
    }
    if (builtIn) {
      const command = task.command ?? defaults.command;
      const args = task.args ?? defaults.args;
      if (type === 'process') dto.execution = { process: command, args: args ?? [], options };
      else {
        options.executable = options.shell?.executable;
        options.shellArgs = options.shell?.args;
        dto.execution = args?.length || typeof command !== 'string' ?
          { command, args: args ?? [], options } : { commandLine: command, options };
      }
    }
    return dto;
  });
}

export function taskFolder(task, workspace) {
  const scope = task.source.scope;
  if (typeof scope === 'number' || !scope) return;
  const uri = URI.revive(scope);
  return workspace.folders.find(folder => folder.uri.toString() === uri.toString());
}

function substitutions(layout, workspace, file, inputs) {
  const folder = layout.folders.length ? workspace : undefined;
  const variables = {
    workspaceFolder: folder, workspaceRoot: folder, workspaceFolderBasename: folder && basename(folder),
    userHome: homedir(), pathSeparator: sep, '/': sep, file,
    fileWorkspaceFolder: file && containingFolder(layout.folders, file)?.uri.fsPath,
    relativeFile: file && folder && relative(folder, file), fileDirname: file && dirname(file),
    fileBasename: file && basename(file), fileExtname: file && extname(file),
    fileBasenameNoExtension: file && basename(file, extname(file)),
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
      throw new Error('Unavailable or unsupported task variable: ' + key);
    });
  };
}

// ShellExecution(command, args) keeps argument boundaries. A commandLine is
// deliberately shell syntax and goes through exactly as displayed for review.
function quoted(value, quoting) {
  if (quoting === 3 || quoting === 'weak') {
    return '"' + value.replace(/(["\\])/g, '\\$1') + '"';
  }
  if (/^[\w@%+=:,./-]+$/.test(value)) return value;
  return "'" + value.replaceAll("'", "'\\''") + "'";
}

function shellCommand(execution, substitute, shell) {
  if (execution.commandLine != null) return substitute(execution.commandLine);
  const inputs = [execution.command, ...(execution.args ?? [])];
  const values = inputs.map(input => substitute(typeof input === 'string' ? input : input?.value));
  if (!shell) return values.map((value, i) => quoted(value, inputs[i].quoting)).join(' ');
  // Windows PowerShell rebuilds the command line for native executables.
  // Escape embedded double quotes and protect a quoted trailing backslash.
  const legacy = shell === 'powershell' && /\.(exe|com)$/i.test(values[0]);
  return '& ' + values.map((value, i) => {
    if (legacy && i > 0) {
      value = value.replace(/(\\*)"/g, '$1$1\\"') || '""';
      if (/\s/.test(value)) value = value.replace(/\\+$/, '$&$&');
    }
    // PowerShell treats typographic apostrophes as string delimiters too.
    return "'" + value.replace(/['\u2018-\u201b]/g, '$&$&') + "'";
  }).join(' ');
}

// The shell for tasks that don't name one, from the settings of the person.
// Those of a workspace could start anything.
export const automation = 'terminal.integrated.automationProfile.'
  + ({ win32: 'windows', darwin: 'osx' }[process.platform] ?? 'linux');

export function plan(task, layout, file, inputs, shell) {
  const folder = taskFolder(task, layout);
  if (!folder && task.source.scope?.scheme) throw new Error('Unknown workspace folder for task ' + task.name);
  // Workspace and global tasks use the first root unless options.cwd overrides it.
  const workspace = (folder?.uri ?? firstFolder(layout)).fsPath;
  const execution = task.execution;
  if (execution?.customExecution) return { custom: true, cwd: workspace, keys: [] };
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
    const kind = /^(powershell|pwsh|cmd)(?:\.exe)?$/.exec(basename(executable).toLowerCase())?.[1];
    const powershell = kind === 'cmd' ? undefined : kind;
    const usual = own.path ? own.args ?? [] : powershell ? ['-NoProfile', '-NonInteractive'] : [];
    const defaults = [...usual, ...powershell ? ['-Command'] : kind ? ['/d', '/c'] : ['-c']];
    const line = shellCommand(execution, sub, powershell);
    if (!line.trim()) throw new Error('The task command is empty');
    args = [...(options.shellArgs ?? defaults).map(sub), line];
  }
  if (!executable) throw new Error('The task executable is empty');
  return { executable, args, cwd, env, keys };
}
