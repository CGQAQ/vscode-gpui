// Keep configuration-only inputs out of task DTOs sent to extensions.
export const inputDefinitions = Symbol('taskInputs');

function* references(execution) {
  if (!execution || execution.customExecution) return;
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
  for (const text of fields) {
    if (typeof text !== 'string') continue;
    for (const [, id] of text.matchAll(/\$\{input:([^}]*)}/g)) yield id;
  }
}

function prompt(definition) {
  const { type, id, description, options, default: initial } = definition;
  // The task review displays resolved arguments in plain text. A command
  // input could also execute arbitrary extension code before any approval.
  if (definition.password) throw new Error('Password task inputs are not supported: ' + id);
  if (type === 'command') throw new Error('Command task inputs are not supported: ' + id);
  if (initial != null && typeof initial !== 'string') throw new Error('Invalid default for task input ' + id);
  const message = {
    type: 'pick', title: 'Task input · ' + (typeof description === 'string' && description || id),
    placeholder: id,
  };
  if (type === 'promptString') {
    message.initialValue = initial;
    return { message, read: value => typeof value === 'string' ? value : undefined };
  }
  if (type !== 'pickString') throw new Error('Unsupported task input type for ' + id);
  if (!Array.isArray(options) || !options.length) throw new Error('Expected choices for task input ' + id);
  const choices = options.map(option => {
    if (typeof option === 'string') return { value: option };
    if (typeof option?.value !== 'string' || (option.label != null && typeof option.label !== 'string')) {
      throw new Error('Invalid choice for task input ' + id);
    }
    return option;
  });
  // The native single-selection picker highlights the first item.
  const preferred = choices.findIndex(option => option.value === initial);
  if (preferred > 0) choices.unshift(...choices.splice(preferred, 1));
  message.items = choices.map(({ value, label }, handle) => ({
    handle, label: label || value,
    description: [label && value, value === initial && '(default)'].filter(Boolean).join(' ') || undefined,
  }));
  return { message, read: handle => Number.isInteger(handle) ? choices[handle]?.value : undefined };
}

export function taskInputs(jobs) {
  // Inputs with the same ID in two folders are distinct. Only jobs from the
  // same parsed configuration share answers, and only for this execution.
  const answers = new Map();
  const prompts = [];
  for (const { execution: { task } } of jobs) {
    const definitions = task[inputDefinitions];
    for (const id of references(task.execution)) {
      if (!answers.has(definitions)) answers.set(definitions, new Map());
      const values = answers.get(definitions);
      if (values.has(id)) continue;
      const matches = Array.isArray(definitions) ? definitions.filter(item => item?.id === id) : [];
      if (!id || matches.length !== 1) {
        throw new Error((matches.length ? 'Ambiguous' : 'Unknown') + ' task input ' + id);
      }
      values.set(id, undefined);
      const { message, read } = prompt(matches[0]);
      prompts.push({
        message,
        accept(reply) {
          const value = read(reply);
          if (typeof value !== 'string') return false;
          values.set(id, value);
          return true;
        },
      });
    }
  }
  return { prompts, values: task => answers.get(task[inputDefinitions]) };
}
