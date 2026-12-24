import { StringDecoder } from 'node:string_decoder';
import { running } from './states.mjs';

// The callback id may identify many launches. Only an active execution id
// selects the exact PTY, including an individual dependency in a task group.
export async function completeCustomExecution(groups, id, code) {
  if (code !== undefined && (!Number.isInteger(code) || code < -2147483648 || code > 2147483647)) {
    throw new Error('Invalid custom task exit code');
  }
  for (const group of groups.values()) {
    if (group.cancelled || !group.ids.has(id)) continue;
    for (const job of group.active) {
      if (job.execution.id !== id || !job.plan.custom || job.cancelled || !job.terminal) continue;
      return job.terminal.complete(code);
    }
  }
  throw new Error('Task to mark as complete not found');
}

// Older clients complete through the task RPC. Current pseudoterminals
// normally report their own exit. A synchronous onDidClose from pty.close()
// must never replace the explicit result or finish the same task twice.
export async function completeCustomTerminal(term, api, code, finish) {
  if (!term.custom || term.closed || term.finished || term.completing) {
    throw new Error('Custom task terminal is no longer active');
  }
  term.completing = true;
  try { await api.$acceptProcessShutdown(term.id, true); }
  finally { await finish(code); }
}

// The desktop owns PTYs. Only the reviewed executable, argv and explicit
// overrides need to cross the bridge. Independent shells never feed the log.
export function createTaskTerminals({ allocate, api, close, emit, start, input, reason }) {
  const retained = new Map();
  async function retire(term) {
    retained.delete(term.id);
    await close(term, reason.Extension);
  }

  return async function task(job, append, started) {
    const { plan, execution: { task } } = job;
    const options = task.presentationOptions ?? {};
    const silent = ['silent', 2].includes(options.reveal);
    const reveal = !silent && !['never', 3].includes(options.reveal);
    const dedicated = ['dedicated', 2].includes(options.panel);
    const slot = ['new', 3].includes(options.panel) ? undefined :
      dedicated ? JSON.stringify([plan.cwd, task.source.label, task.name]) : 'shared';
    // Never reuse a live pane. A new terminal ID also isolates late process
    // messages from the next run, including reruns with the same task ID.
    if (slot) {
      const previous = [...retained.values()].find(term => term.slot === slot);
      if (previous) await retire(previous);
    }
    const term = allocate(undefined, task.name, !!plan.custom, true);
    const decoder = new StringDecoder('utf8');
    const ended = Promise.withResolvers();
    const show = () => emit(term, 'show', { preserveFocus: term.preserveFocus ?? (options.focus !== true) });
    term.desktopTask = true;
    term.slot = slot;
    term.append = append;
    term.processId = started;
    term.output = data => append(decoder.write(Buffer.from(data, 'base64')));
    term.finish = async (code, cancelled = false, error) => {
      if (term.finished) return;
      term.finished = true;
      term.started = false;
      term.finish = undefined;
      job.exitFailed = !!code || !!error;
      term.append(decoder.end());
      term.append = term.output = term.processId = undefined;
      if (cancelled) job.cancelled = true;
      if (!term.closed) {
        if (!term.opened || options.close === true || job.cancelled || error) {
          await close(term, term.stopping ?? reason.Process, code);
        } else {
          const message = code ? 'Exited with code ' + code : 'Completed';
          emit(term, 'title', { name: task.name + ' · ' + message });
          if (silent && code) show();
          retained.set(term.id, term);
          term.onClose = () => retained.delete(term.id);
          // Bound retained terminal scrollback across repeated runs.
          if (retained.size > 32) await retire(retained.values().next().value);
        }
      }
      if (error) ended.reject(new Error(error));
      else ended.resolve(code);
    };
    await api.$acceptTerminalOpened(term.id, undefined, term.name, { name: term.name });
    const tell = state => { if (term.opened && !term.closed) emit(term, 'status', state); };
    return {
      id: term.id, tell,
      complete: code => completeCustomTerminal(term, api, code, term.finish),
      async run() {
        if (term.closed || term.finished || term.completing) return ended.promise;
        const env = Object.fromEntries(plan.keys.map(key => [key, plan.env[key] ?? null]));
        emit(term, 'open', {
          name: term.name, custom: term.custom, task: true, cwd: plan.cwd,
          shell: plan.executable, args: plan.args ?? [], strict: false, env,
        });
        term.opened = true;
        // Nobody knows when a background task is done if nothing looks at it.
        if (!task.isBackground || job.matcher.looks) tell(running);
        if (term.showRequested ?? reveal) show();
        if (term.custom) await start(term);
        else for (const text of term.pending.splice(0)) input(term, text);
        return ended.promise;
      },
      async stop() {
        if (term.closed || term.finished) return;
        await close(term, reason.User);
      },
    };
  };
}
