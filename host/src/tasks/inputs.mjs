import { collectInputs } from '../configuration-inputs.mjs';

// Keep configuration-only inputs out of task DTOs sent to extensions.
export const inputDefinitions = Symbol('taskInputs');

function inputFields(execution) {
  if (!execution || execution.customExecution) return [];
  const { options = {} } = execution;
  const fields = [options.cwd, ...Object.values(options.env ?? {})];
  if (execution.process != null) fields.push(execution.process, ...(execution.args ?? []));
  else {
    fields.push(options.executable, ...(options.shellArgs ?? []));
    if (execution.commandLine != null) fields.push(execution.commandLine);
    else for (const arg of [execution.command, ...(execution.args ?? [])]) {
      fields.push(typeof arg === 'string' ? arg : arg?.value);
    }
  }
  return fields;
}

// Snapshot editor and scoped configuration variables before an input
// command can change focus. Never expand variables inside a user's answer.
const hostVariables = new Set(['selectedText', 'lineNumber', 'columnNumber', 'config', 'extensionInstallFolder',
  'fileDirnameBasename', 'fileWorkspaceFolderBasename', 'relativeFileDirname', 'cwd', 'workspaceRootFolderName']);

export async function taskInputs(jobs, review, resolveVariables) {
  // Jobs share answers only within their own parsed configuration and run.
  const answers = new Map(), variables = new Map();
  const prompts = [];
  for (const { execution: { task } } of jobs) {
    const definitions = task[inputDefinitions];
    if (!answers.has(definitions)) answers.set(definitions, new Map());
    const values = answers.get(definitions);
    const fields = inputFields(task.execution);
    collectInputs(fields, {
      definitions, values, prompts, kind: 'task', review: () => review(task),
    });
    const tokens = new Set();
    for (const field of fields) {
      if (typeof field !== 'string') continue;
      for (const [token, name] of field.matchAll(/\$\{([^}:]+)(?::[^}]*)?}/g)) {
        if (hostVariables.has(name)) tokens.add(token);
      }
    }
    if (tokens.size) variables.set(task, await resolveVariables(task, [...tokens]));
  }
  return { prompts, values(task) {
    const values = answers.get(task[inputDefinitions]);
    return variables.has(task) ? new Map([...values, ...variables.get(task)]) : values;
  } };
}
