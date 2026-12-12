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

export function taskInputs(jobs, review) {
  // Jobs share answers only within their own parsed configuration and run.
  const answers = new Map();
  const prompts = [];
  for (const { execution: { task } } of jobs) {
    const definitions = task[inputDefinitions];
    if (!answers.has(definitions)) answers.set(definitions, new Map());
    const values = answers.get(definitions);
    collectInputs(inputFields(task.execution), {
      definitions, values, prompts, kind: 'task', review: () => review(task),
    });
  }
  return { prompts, values: task => answers.get(task[inputDefinitions]) };
}
