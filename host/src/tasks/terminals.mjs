import { StringDecoder } from 'node:string_decoder';
import { say } from '../words.mjs';
import { running } from './states.mjs';
import { visiblePlan } from './configuration.mjs';
import { closing, icon, looks, opening } from './looks.mjs';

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
export function createTaskTerminals({ allocate, api, close, emit, start, input, reason, folderOf, showProblems }) {
  const retained = new Map(), open = new Set();
  async function retire(term) {
    retained.delete(term.id);
    await close(term, reason.Extension);
  }

  /** A terminal whose task has ended, for the next one. */
  function idle({ panel, group }, key) {
    if (panel === 'new') return;
    const terms = [...retained.values()].filter(term => term.look.panel === panel);
    return terms.findLast(term => term.key === key)
      ?? (panel === 'shared' ? terms.find(term => term.look.group === group) : undefined);
  }

  return async function task(job, append, started) {
    const { plan, execution: { task } } = job;
    const look = looks(task), shown = visiblePlan(plan);
    const key = JSON.stringify([plan.cwd, task.source.label, task.name]);
    // The next task gets a new terminal in the place of the old one, below
    // its text. Late messages of the old process have another ID.
    const previous = idle(look, key);
    if (previous) retained.delete(previous.id);
    const term = allocate(undefined, task.name, !!plan.custom, true);
    const decoder = new StringDecoder('utf8');
    const ended = Promise.withResolvers();
    const show = () => emit(term, 'show', { preserveFocus: term.preserveFocus ?? !look.focus });
    term.desktopTask = true;
    term.look = look;
    term.key = key;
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
      if (!term.opened && previous && !previous.closed) retained.set(previous.id, previous);
      if (!term.closed) {
        if (!term.opened || look.close || job.cancelled || error) {
          await close(term, term.stopping ?? reason.Process, code);
        } else {
          emit(term, 'data', { text: closing(shown, code, look) });
          if (!look.keepsName) emit(term, 'title', { name: task.name + ' · ' + (code ? say`Exited with code ${code}` : say('Completed')) });
          retained.set(term.id, term);
          // Bound retained terminal scrollback across repeated runs.
          if (retained.size > 32) await retire(retained.values().next().value);
        }
      }
      if (error) ended.reject(new Error(error));
      else ended.resolve(code);
    };
    term.onClose = () => {
      retained.delete(term.id);
      open.delete(term);
    };
    await api.$acceptTerminalOpened(term.id, undefined, term.name, { name: term.name });
    const tell = state => { if (term.opened && !term.closed) emit(term, 'status', state); };
    return {
      id: term.id, tell,
      complete: code => completeCustomTerminal(term, api, code, term.finish),
      async run() {
        if (term.closed || term.finished || term.completing) return ended.promise;
        const env = Object.fromEntries(plan.keys.map(key => [key, plan.env[key] ?? null]));
        const old = previous && !previous.closed ? previous : undefined;
        const beside = !old && look.group && [...open].find(other => other.look.group === look.group);
        emit(term, 'open', {
          name: term.name, custom: term.custom, task: true, cwd: plan.cwd, ...icon({ ...task, icon: job.icon }),
          shell: plan.executable, args: plan.args ?? [], line: plan.line, strict: false, env,
          message: look.echo ? opening(task, shown, folderOf(task)) : undefined,
          replaces: old?.id, clear: old && look.clear || undefined, parentId: beside ? beside.id : undefined,
        });
        term.opened = true;
        open.add(term);
        if (old) await retire(old);
        // Nobody knows when a background task is done if nothing looks at it.
        if (!task.isBackground || job.matcher.looks) tell(running);
        if (term.showRequested === undefined && look.problems === 'always') showProblems();
        else if (term.showRequested ?? (look.focus || look.reveal === 'always')) show();
        if (term.custom) await start(term);
        else for (const text of term.pending.splice(0)) input(term, text);
        return ended.promise;
      },
      /** What the matchers found at the end, or in one round of a task in the background. */
      found(count, errors, code) {
        if (term.closed || !term.opened) return;
        if (look.problems === 'onproblem' && (term.finished ? count : errors)) showProblems();
        else if (look.reveal === 'silent' && (code || errors)) show();
      },
      async stop() {
        if (term.closed || term.finished) return;
        await close(term, reason.User);
      },
    };
  };
}
