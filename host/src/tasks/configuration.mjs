import { readFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname, extname, join, relative, resolve, sep } from 'node:path';
import { parse } from 'vs/base/common/json.js';
import { URI } from 'vs/base/common/uri.js';

const platform = { darwin: 'osx', linux: 'linux', win32: 'windows' }[process.platform];
const generic = new Set([
  'label', 'detail', 'group', 'options', 'presentation', 'problemMatcher', 'runOptions',
  'isBackground', 'dependsOn', 'dependsOrder', 'windows', 'linux', 'osx', 'hide',
]);
const override = item => ({ ...item, ...item?.[platform] });
const list = value => value == null ? [] : Array.isArray(value) ? value : [value];

// Use the upstream JSONC parser. No runOn mode is acted on, including folderOpen.
export async function workspaceTasks(workspace) {
  let source;
  try { source = await readFile(join(workspace, '.vscode', 'tasks.json'), 'utf8'); }
  catch (error) {
    if (error.code === 'ENOENT') return [];
    throw error;
  }
  const errors = [];
  const config = parse(source.replace(/^\uFEFF/, ''), errors, { allowTrailingComma: true });
  if (errors.length || !Array.isArray(config?.tasks)) {
    throw new Error('Expected a valid .vscode/tasks.json with a tasks array');
  }
  if (config.version && config.version !== '2.0.0') throw new Error('Only tasks.json version 2.0.0 is supported');
  const defaults = override(config);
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
      source: { label: '.vscode/tasks.json', scope: URI.file(workspace) },
      group: group && { _id: group.kind ?? group, isDefault: group.isDefault },
      isBackground, detail, problemMatchers: matches, presentationOptions: task.presentation,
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

function expand(value, workspace, file) {
  if (typeof value !== 'string') throw new Error('Expected a string in the command, arguments or environment');
  const variables = {
    workspaceFolder: workspace, workspaceRoot: workspace, workspaceFolderBasename: basename(workspace),
    userHome: homedir(), pathSeparator: sep, '/': sep, file,
    relativeFile: file && relative(workspace, file), fileDirname: file && dirname(file),
    fileBasename: file && basename(file), fileExtname: file && extname(file),
    fileBasenameNoExtension: file && basename(file, extname(file)),
  };
  return value.replace(/\$\{([^}]+)\}/g, (_, key) => {
    if (key.startsWith('env:')) return process.env[key.slice(4)] ?? '';
    if (Object.hasOwn(variables, key) && variables[key] != null) return variables[key];
    throw new Error('Unavailable or unsupported task variable: ' + key);
  });
}

// ShellExecution(command, args) keeps argument boundaries. A commandLine is
// deliberately shell syntax and goes through exactly as displayed for review.
function quoted(input, substitute) {
  const value = substitute(typeof input === 'string' ? input : input?.value);
  if (input.quoting === 3 || input.quoting === 'weak') {
    return '"' + value.replace(/(["\\])/g, '\\$1') + '"';
  }
  if (/^[\w@%+=:,./-]+$/.test(value)) return value;
  return "'" + value.replaceAll("'", "'\\''") + "'";
}

export function plan(task, workspace, file) {
  const execution = task.execution;
  if (execution?.customExecution) return { custom: true, cwd: workspace, keys: [] };
  if (!execution) throw new Error('No task provider resolved ' + task.name);
  const sub = value => expand(value, workspace, file);
  const { options = {} } = execution;
  const cwd = resolve(workspace, sub(options.cwd ?? workspace));
  const env = { ...process.env };
  const keys = Object.keys(options.env ?? {});
  for (const key of keys) {
    const value = options.env[key];
    if (value === null) delete env[key];
    else env[key] = sub(value);
  }
  let executable;
  let args;
  if (execution.process != null) {
    executable = sub(execution.process);
    args = (execution.args ?? []).map(sub);
  } else {
    executable = sub(options.executable || process.env.SHELL || '/bin/sh');
    const line = execution.commandLine != null ? sub(execution.commandLine) :
      [execution.command, ...(execution.args ?? [])].map(arg => quoted(arg, sub)).join(' ');
    if (!line.trim()) throw new Error('The task command is empty');
    args = [...(options.shellArgs ?? ['-c']).map(sub), line];
  }
  if (!executable) throw new Error('The task executable is empty');
  return { executable, args, cwd, env, keys };
}
