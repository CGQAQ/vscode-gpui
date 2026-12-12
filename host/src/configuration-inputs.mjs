import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellation } from 'vs/base/common/async.js';

function prompt(definition, kind) {
  const { type, id, description, options, default: initial } = definition;
  // Resolved arguments are visible in the native review and debugger.
  if (definition.password) throw new Error('Password ' + kind + ' inputs are not supported: ' + id);
  if (initial != null && typeof initial !== 'string') throw new Error('Invalid default for ' + kind + ' input ' + id);
  const message = {
    type: 'pick', title: (kind === 'debug' ? 'Debug' : 'Task') + ' input · ' + (typeof description === 'string' && description || id),
    placeholder: id,
  };
  if (type === 'promptString') {
    message.initialValue = initial;
    return { message, read: value => typeof value === 'string' ? value : undefined };
  }
  if (type !== 'pickString') throw new Error('Unsupported ' + kind + ' input type for ' + id);
  if (!Array.isArray(options) || !options.length) throw new Error('Expected choices for ' + kind + ' input ' + id);
  const choices = options.map(option => {
    if (typeof option === 'string') return { value: option };
    if (typeof option?.value !== 'string' || (option.label != null && typeof option.label !== 'string')) {
      throw new Error('Invalid choice for ' + kind + ' input ' + id);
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

// Launch configurations can contain nested arrays and objects. The task
// caller passes only execution fields that are actually substituted.
function* references(value) {
  if (typeof value === 'string') {
    for (const [variable] of value.matchAll(/\$\{[^}]+}/g)) yield variable;
  } else if (value && typeof value === 'object') {
    for (const part of Object.values(value)) yield* references(part);
  }
}

// Validate every referenced definition before opening a picker or running
// any command. Substitution is a separate pass, so answers remain literal.
export function collectInputs(config, { kind, definitions, values, prompts, review, aliases }) {
  const variables = new Set(references(config));
  for (const variable of variables) {
    const key = variable.slice(2, -1);
    if (values.has(key)) continue;
    let definition;
    if (key.startsWith('command:')) {
      const id = key.slice(8);
      const command = aliases && Object.hasOwn(aliases, id) ? aliases[id] : id;
      // Code - OSS gives a direct command the launch configuration or the
      // collection of unresolved task variables, as one argument.
      definition = { id, type: 'command', command, args: kind === 'debug' ? config : [...variables] };
    } else if (key.startsWith('input:')) {
      const id = key.slice(6);
      const matches = Array.isArray(definitions) ? definitions.filter(item => item?.id === id) : [];
      if (!id || matches.length !== 1) {
        throw new Error((matches.length ? 'Ambiguous' : 'Unknown') + ' ' + kind + ' input ' + id);
      }
      definition = matches[0];
    } else continue;
    values.set(key, undefined);
    if (definition.type !== 'command') {
      prompts.push({ ...prompt(definition, kind), values, key });
      continue;
    }
    const { command, args, id } = definition;
    if (definition.password || !id || typeof command !== 'string' || !command.trim() || /[\x00-\x1f]/.test(command)) {
      throw new Error('Command ' + kind + ' input requires a command ID: ' + id);
    }
    // Snapshot the exact argument displayed in the trusted native panel.
    // Never pass a mutable reference to a provider after consent.
    const argument = args === undefined ? undefined : JSON.stringify(args);
    const message = {
      ...review(), type: 'taskConfirm', inputCommand: true, environment: [],
      command: argument === undefined ? [command] : [command, argument],
    };
    prompts.push({ message, command, argument, values, key });
  }
}

// Cancelling a wait cannot undo extension code already run. Bind cancellation
// to this approval ID so a late click can never cancel a later task or session.
export function createInputResolver({ request, execute, send }) {
  const pending = new Map();
  async function resolve(prompts, token) {
    for (const { message, read, command, argument, values, key } of prompts) {
      const reply = await request(message, token);
      if (!reply.ok || token.isCancellationRequested) return false;
      if (!command) {
        const value = read(reply.value);
        if (typeof value !== 'string') return false;
        values.set(key, value);
        continue;
      }
      if (reply.value !== true) return false;
      const id = reply.requestId;
      const source = new CancellationTokenSource(token);
      pending.set(id, source);
      try {
        const args = argument === undefined ? [] : [JSON.parse(argument)];
        const value = await raceCancellation(execute(command, args), source.token);
        if (source.token.isCancellationRequested || value == null) return false;
        if (typeof value !== 'string') throw new Error('Input command must return a string: ' + command);
        values.set(key, value);
      } finally {
        pending.delete(id);
        source.dispose();
        send({ type: 'task', event: { op: 'inputDone', id, ok: values.get(key) !== undefined } });
      }
    }
    return !token.isCancellationRequested;
  }
  return { resolve, cancel: ({ id }) => pending.get(id)?.cancel() };
}
