import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellation } from 'vs/base/common/async.js';
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { replaceState } from './profile-files.mjs';
import { say } from './words.mjs';

const sections = { task: 'tasks', debug: 'launch' };
const missing = (id, type, name) => new Error(say`Input variable '${id}' is of type '${type}' and must include '${name}'.`);

function check({ type, id, options }) {
  if (type === 'promptString') return;
  if (type !== 'pickString') throw new Error(say`Input variable '${id}' can only be of type 'promptString', 'pickString', or 'command'.`);
  if (!Array.isArray(options)) throw missing(id, type, 'options');
  if (!options.every(option => typeof (option?.value ?? option) === 'string')) throw missing(id, type, 'value');
}

/** The question for a value. What was the answer the last time comes before the usual one. */
function question({ type, id, description, options, default: usual, password }, kind, last) {
  const message = {
    type: 'pick', title: (kind === 'debug' ? 'Debug' : 'Task') + ' input · ' + (typeof description === 'string' && description || id),
    placeholder: id, options: { ignoreFocusOut: true },
  };
  if (type === 'promptString') {
    if (password) message.options.password = true;
    message.initialValue = last ?? (typeof usual === 'string' ? usual : undefined);
    return { message, read: value => typeof value === 'string' ? value : undefined };
  }
  const choices = [];
  for (const option of options) {
    const value = option.value ?? option, label = typeof option.label === 'string' && option.label;
    const choice = { value, label: label ? label + ': ' + value : value, description: value === usual ? '(Default)' : undefined };
    if (value === usual || value === (last ?? usual)) choices.unshift(choice);
    else choices.push(choice);
  }
  message.items = choices.map(({ label, description }, handle) => ({ handle, label, description }));
  return { message, read: handle => Number.isInteger(handle) ? choices[handle]?.value : undefined };
}

/** The last answers in a workspace. Passwords are never among them. */
export function lastAnswers(file) {
  function read() {
    try { return JSON.parse(readFileSync(file, 'utf8')).filter(entry => entry.length === 2 && entry.every(text => typeof text === 'string')); }
    catch { return []; }
  }
  return {
    get: key => read().find(([name]) => name === key)?.[1],
    set(key, value) {
      const others = read().filter(([name]) => name !== key);
      try {
        mkdirSync(dirname(file), { recursive: true });
        replaceState(file, [...others, [key, value]].slice(-5));
      } catch {}
    },
  };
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
// The names of passwords go into `secrets`.
export function collectInputs(config, { kind, definitions, values, prompts, review, aliases, secrets }) {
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
      if (!Array.isArray(definitions)) {
        throw new Error(`Variable '${id}' must be defined in an 'inputs' section of the debug or task configuration.`);
      }
      // The last one counts if several have the name.
      definition = definitions.findLast(item => item?.id === id);
      if (!id || !definition) {
        throw new Error(say`Undefined input variable '${id}' encountered. Remove or define '${id}' to continue.`);
      }
    } else continue;
    values.set(key, undefined);
    if (definition.type !== 'command') {
      check(definition);
      if (definition.type === 'promptString' && definition.password) secrets?.add(key);
      prompts.push({ definition, kind, values, key });
      continue;
    }
    const { command, args, id } = definition;
    if (!id || typeof command !== 'string' || !command.trim() || /[\x00-\x1f]/.test(command)) {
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
export function createInputResolver({ request, execute, send, answers }) {
  const pending = new Map();
  async function resolve(prompts, token) {
    for (const { definition, kind, message, command, argument, values, key } of prompts) {
      if (definition) {
        const name = sections[kind] + '.' + definition.id, open = !(definition.type === 'promptString' && definition.password);
        const { message, read } = question(definition, kind, open ? answers?.get(name) : undefined);
        const reply = await request(message, token);
        if (!reply.ok || token.isCancellationRequested) return false;
        const value = read(reply.value);
        if (typeof value !== 'string') return false;
        values.set(key, value);
        if (open) answers?.set(name, value);
        continue;
      }
      const reply = await request(message, token);
      if (!reply.ok || token.isCancellationRequested) return false;
      if (reply.value !== true) return false;
      const id = reply.requestId;
      const source = new CancellationTokenSource(token);
      pending.set(id, source);
      try {
        const args = argument === undefined ? [] : [JSON.parse(argument)];
        const value = await raceCancellation(execute(command, args), source.token);
        if (source.token.isCancellationRequested) return false;
        if (value == null) {
          // As in Code - OSS the text of an input stays, for example of one
          // that only ends all tasks. A direct command without a value gives up.
          if (!key.startsWith('input:')) return false;
          values.set(key, '${' + key + '}');
          continue;
        }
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
