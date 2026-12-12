import { TerminalExitReason as Reason } from 'vs/platform/terminal/common/terminal.js';
import { MergedEnvironmentVariableCollection } from 'vs/platform/terminal/common/environmentVariableCollection.js';
import { relative, resolve, sep } from 'node:path';
import { filePath } from './documents.mjs';

// Code - OSS allocates a temporary UUID before its terminal-open notification.
// Accept both IDs so immediate calls to show(), sendText() and dispose() work.
export function createTerminals({ ext, send, dispatch, workspace, report }) {
  const api = ext.ExtHostTerminalService;
  const entries = new Map();
  const collections = new Map();
  let sequence = 0;
  let active;
  const emit = (term, op, data = {}) => send({ type: 'terminal', event: { id: term.id, op, ...data } });

  function allocate(alias, name, custom, task) {
    const term = { id: ++sequence, alias, name, custom, task, pending: [] };
    entries.set(term.id, term);
    if (alias) entries.set(alias, term);
    return term;
  }

  async function select(term) {
    if (active === term) return;
    active = term;
    await api.$acceptActiveTerminalChanged(term?.id ?? null);
  }

  async function close(term, reason, code) {
    if (!term || term.closed) return;
    term.closed = true;
    entries.delete(term.id);
    entries.delete(term.alias);
    try {
      if (active === term) await select(undefined);
      if (term.custom && reason !== Reason.Process) await api.$acceptProcessShutdown(term.id, true);
    } catch (error) { report(error); }
    if (!term.task) emit(term, 'close');
    try { await api.$acceptTerminalClosed(term.id, code, reason); }
    finally { term.finish?.(code); }
  }

  async function start(term) {
    if (term.closed) return;
    const dimensions = term.dimensions ?? { columns: 80, rows: 24 };
    const error = await api.$startExtensionTerminal(term.id, dimensions);
    if (error) throw new Error(error.message);
    term.started = true;
    for (const text of term.pending.splice(0)) await api.$acceptProcessInput(term.id, text);
  }

  function input(term, text) {
    if (!term) return;
    if (!term.custom) emit(term, 'input', { text });
    else if (term.started) return api.$acceptProcessInput(term.id, text);
    else term.pending.push(text);
  }

  async function lookup(id) {
    const term = entries.get(id);
    // An extension can call show/sendText in the same turn as createTerminal.
    if (term?.preparing) await term.preparing;
    return term;
  }

  async function open(alias, config) {
    const name = config.name || 'Terminal';
    const custom = !!config.isExtensionCustomPtyTerminal;
    const cwd = config.cwd && typeof config.cwd === 'object' ? filePath(config.cwd) : config.cwd || workspace;
    const term = allocate(alias, name, custom, false);
    const env = Object.assign(Object.create(null), config.env);
    // Inherit only the values affected by a collection. Never mutate the host
    // environment or send its unrelated variables over the workbench pipe.
    if (!custom && !config.strictEnv && collections.size) {
      const path = relative(workspace, resolve(workspace, cwd));
      const scope = path === '..' || path.startsWith('..' + sep) ? undefined : { workspaceFolder: { index: 0 } };
      const merged = new MergedEnvironmentVariableCollection(collections);
      const inherited = Object.create(null);
      for (const key of merged.getVariableMap(scope).keys()) {
        inherited[key] = Object.hasOwn(env, key) ? env[key] : process.env[key];
      }
      term.preparing = merged.applyToProcessEnvironment(inherited, scope);
      await term.preparing;
      term.preparing = undefined;
      for (const [key, value] of Object.entries(inherited)) {
        if (value !== process.env[key] || Object.hasOwn(env, key)) env[key] = value;
      }
    }
    emit(term, 'open', { name, custom: term.custom, cwd, shell: config.shellPath,
      args: Array.isArray(config.shellArgs) ? config.shellArgs : config.shellArgs ? [config.shellArgs] : [],
      env, strict: !!config.strictEnv, message: config.initialText });
    await api.$acceptTerminalOpened(term.id, alias, name, { name });
    // The upstream listener attaches after $createTerminal resolves.
    if (term.custom) setImmediate(() => dispatch(start(term).catch(async error => {
      await close(term, Reason.Extension, 1);
      throw error;
    })));
  }

  async function task(name, append) {
    const term = allocate(undefined, name, true, true);
    term.append = append;
    const ended = new Promise(resolve => { term.finish = resolve; });
    await api.$acceptTerminalOpened(term.id, undefined, name, { name });
    return {
      id: term.id,
      async run() { await start(term); return ended; },
      stop: () => close(term, Reason.User),
    };
  }

  return {
    task,
    async handle(event) {
      const { op, id, text, columns, rows } = event;
      const term = entries.get(id);
      if (op === 'select') return select(term);
      if (!term || term.task) return;
      if (op === 'close') return close(term, Reason.User);
      if (op === 'exit') return close(term, Reason.Process, event.code);
      if (op === 'pid') return api.$acceptTerminalProcessId(id, event.pid);
      if (op === 'input') {
        await api.$acceptTerminalInteraction(id);
        return input(term, text);
      }
      if (op === 'resize') {
        term.dimensions = { columns, rows };
        await api.$acceptTerminalDimensions(id, columns, rows);
        if (term.started) await api.$acceptProcessResize(id, columns, rows);
      }
    },
    service: {
      $registerProcessSupport() {},
      $setEnvironmentVariableCollection(id, _persistent, entries) {
        if (entries?.length) collections.set(id, { map: new Map(entries) });
        else collections.delete(id);
      },
      $createTerminal: open,
      $dispose: async id => close(await lookup(id), Reason.Extension),
      $sendText: async (id, text, execute) => input(await lookup(id), text + (execute ? '\r' : '')),
      async $show(id, preserveFocus) {
        const term = await lookup(id);
        if (term) emit(term, term.task ? 'showTasks' : 'show', { preserveFocus: !!preserveFocus });
      },
      async $hide(id) {
        const term = await lookup(id);
        if (term) emit(term, term.task ? 'hideTasks' : 'hide');
      },
      $sendProcessData(id, text) {
        const term = entries.get(id);
        if (term?.task) term.append(text);
        else if (term) emit(term, 'data', { text });
      },
      $sendProcessReady: (id, pid) => api.$acceptTerminalProcessId(id, pid > 0 ? pid : undefined),
      $sendProcessProperty(id, property) {
        if (property.type === 'title' && entries.has(id)) {
          emit(entries.get(id), 'title', { name: property.value });
          return api.$acceptTerminalTitleChange(id, property.value);
        }
      },
      $sendProcessExit: (id, code) => close(entries.get(id), Reason.Process, code),
    },
  };
}
