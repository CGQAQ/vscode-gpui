import { collectInputs } from '../configuration-inputs.mjs';

// Keep configuration-only inputs out of task DTOs sent to extensions.
export const inputDefinitions = Symbol('taskInputs');

const texts = value => typeof value === 'string' ? [value] : value && typeof value === 'object' ? Object.values(value).flatMap(texts) : [];

function inputFields({ definition, execution }) {
  if (!execution) return [];
  // The callback gets the definition with values.
  if (execution.customExecution) return texts(definition);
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

// These come from the plan of the task, or from an answer.
const known = new Set(['input', 'command', 'env', 'workspaceFolder', 'workspaceRoot', 'workspaceFolderBasename', 'userHome',
  'pathSeparator', '/', 'execPath', 'execInstallFolder', 'file', 'fileWorkspaceFolder', 'relativeFile', 'fileDirname', 'fileBasename', 'fileExtname',
  'fileBasenameNoExtension']);
const scoped = new Set(['workspaceFolder', 'workspaceRoot', 'workspaceFolderBasename', 'input', 'command', 'env']);

/** The variables in some texts that only the extension host can tell. The one of another computer knows all of them. */
export function hostTokens(fields, isThere = false) {
  const tokens = new Set();
  for (const field of fields) {
    if (typeof field !== 'string') continue;
    for (const [token, name, colon] of field.matchAll(/\$\{([^}:]+)(:)?[^}]*}/g)) {
      const own = isThere ? ['input', 'command'].includes(name) : known.has(name) && (!colon || scoped.has(name));
      if (!own) tokens.add(token);
    }
  }
  return [...tokens];
}

// Snapshot editor and scoped configuration variables before an input
// command can change focus. Never expand variables inside a user's answer.
export async function taskInputs(jobs, review, resolveVariables, { isThere, shell } = {}) {
  // Jobs share answers only within their own parsed configuration and run.
  const answers = new Map(), variables = new Map(), secrets = new Map();
  const prompts = [];
  for (const { execution: { task } } of jobs) {
    const definitions = task[inputDefinitions];
    if (!answers.has(definitions)) {
      answers.set(definitions, new Map());
      secrets.set(definitions, new Set());
    }
    const values = answers.get(definitions);
    const fields = inputFields(task);
    collectInputs(fields, {
      definitions, values, prompts, kind: 'task', review: () => review(task), secrets: secrets.get(definitions),
    });
    // The shell of the settings can have variables, too.
    const { path, args = [], env = {} } = shell ?? {};
    const tokens = hostTokens(isThere ? [...fields, path, ...args, ...Object.values(env)] : fields, isThere);
    if (tokens.length) variables.set(task, await resolveVariables(task, tokens));
  }
  function values(task) {
    const values = answers.get(task[inputDefinitions]);
    return variables.has(task) ? new Map([...values, ...variables.get(task)]) : values;
  }
  return {
    prompts, values,
    /** The same without passwords, for everything that people see. Nothing if there are none. */
    shown(task) {
      const hidden = secrets.get(task[inputDefinitions]);
      if (!hidden.size) return;
      return new Map([...values(task)].map(([key, value]) => [key, hidden.has(key) ? '${' + key + '}' : value]));
    },
  };
}
