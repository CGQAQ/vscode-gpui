import { execFile, spawn } from 'node:child_process';
import { join } from 'node:path';
import { promisify, stripVTControlCharacters } from 'node:util';
import { ended, running } from './states.mjs';

const executeFile = promisify(execFile);

// Bound traffic into the workbench even if a task produces output much faster
// than the UI can draw it. Keep the tail and mark omitted text explicitly.
function outputBuffer(send) {
  const limit = 64 * 1024;
  let text = '';
  let skipped = false;
  let timer;
  function flush() {
    clearTimeout(timer);
    timer = undefined;
    if (!text) return;
    const prefix = skipped ? '\n[… output truncated …]\n' : '';
    send({ op: 'output', text: prefix + stripVTControlCharacters(text) });
    text = '';
    skipped = false;
  }
  return {
    append(chunk) {
      text += chunk;
      if (text.length > limit) {
        text = text.slice(-limit);
        if (/^[\uDC00-\uDFFF]/.test(text)) text = text.slice(1);
        skipped = true;
      }
      timer ??= setTimeout(flush, 50);
    },
    flush,
  };
}

export function stop(job, force = false) {
  if (!job) return;
  job.cancelled = true;
  if (job.terminal) return job.terminal.stop();
  return killProcess(job, force);
}

async function stopWindowsTree(child) {
  // Inherited output pipes can remain open after the task exits. Never submit
  // an exited process's PID to taskkill, since it could have been reused.
  if (child.exitCode !== null || child.signalCode !== null) return;
  try {
    const taskkill = join(process.env.SystemRoot, 'System32', 'taskkill.exe');
    await executeFile(taskkill, ['/PID', String(child.pid), '/T', '/F'], {
      windowsHide: true, timeout: 1500,
    });
  } catch {
    // Fall back to the original process handle if taskkill is unavailable.
    child.kill('SIGKILL');
  }
}

function killProcess(job, force) {
  // A number from another computer can belong to anybody here.
  if (!job.pid || job.closed || job.plan?.far) return;
  if (process.platform === 'win32') return job.stopping ??= stopWindowsTree(job.child);
  // Unix jobs run in their own process group.
  try {
    process.kill(-job.pid, force ? 'SIGKILL' : 'SIGTERM');
  } catch (error) {
    if (error.code !== 'ESRCH') throw error;
  }
  if (!force && !job.escalation) job.escalation = setTimeout(() => killProcess(job, true), 500);
}

/** Keep the callback of a task from the moment that it is accepted. Its
 * provider can go while the task still waits for others. */
export async function reserve(job, api) {
  if (job.reserved) return;
  job.reserved = true;
  // executeTask has already installed its exact custom callback under id.
  // Native launches resolve the registered callback by its discovery key.
  const { id } = job.execution;
  await api.$onWillStartTask(job.callback ?? id, id);
}

/** `tell` hears of each step, by the names of Code - OSS. */
export async function run(job, api, send, terminals, tell) {
  const { execution, plan } = job;
  const { id, task } = execution;
  const background = !!task.isBackground;
  const buffer = outputBuffer(send);
  let problems, notifications = Promise.resolve();
  function matcherStatus(hasErrors) {
    // Queue status changes in output order. The extension host already has
    // this execution, so avoid sending the whole task on every watch cycle.
    const execution = { id };
    notifications = notifications.then(() => hasErrors === undefined
      ? api.$onDidStartTaskProblemMatchers({ execution })
      : api.$onDidEndTaskProblemMatchers({ execution, hasErrors })).catch(err => { error ??= err.message; });
  }
  function output(chunk, stream = 0) {
    buffer.append(chunk);
    if (!background && !looked) {
      looked = true;
      tell(job, 'problemMatcherStarted');
    }
    problems?.append(chunk, stream);
  }
  async function processStarted(pid) {
    tell(job, 'processStarted');
    await api.$onDidStartTaskProcess({ id, processId: pid });
  }
  if (plan.custom) tell(job, 'customExecutionAccepted');
  tell(job, 'acquiredInput');
  let looked = false, hasBegun = false, isActive = !background || !!job.matcher.active;
  job.wasActive = isActive;
  let code;
  let error;
  send({ op: 'started', name: task.name });
  try {
    await reserve(job, api);
    if (terminals.desktopTask) {
      job.terminal = await terminals.desktopTask(job, output, async pid => {
        if (!job.pid && pid > 0) {
          job.pid = pid;
          await processStarted(pid);
        }
      });
    } else if (plan.custom) job.terminal = await terminals.task(task.name, output);
    // Code - OSS reconstructs native task events using a CustomExecution map
    // indexed by the execution id. Leave the original provider DTO untouched.
    const event = job.callback ? { id, task: { ...task, _id: id } } : execution;
    hasBegun = true;
    tell(job, 'start');
    if (isActive) tell(job, 'active');
    await api.$onDidStartTask(event, job.terminal?.id ?? -1, plan.definition ?? task.definition);
    tell(job, 'changed');
    if (job.cancelled) return;
    problems = job.matcher.start(job.watch, () => job.cancelled, matcherStatus, (state, count, errors) => {
      isActive = state === running;
      job.wasActive ||= isActive;
      tell(job, isActive ? 'active' : 'inactive');
      if (!isActive) tell(job, errors ? 'problemMatcherFoundErrors' : 'problemMatcherEnded');
      job.terminal?.tell?.(state);
      job.terminal?.found?.(count, errors);
    });
    if (job.terminal) {
      code = await job.terminal.run();
      return;
    }
    if (plan.far) throw new Error('Tasks of another computer need a terminal.');
    const child = spawn(plan.executable, plan.args, {
      cwd: plan.cwd, env: plan.env, stdio: ['ignore', 'pipe', 'pipe'],
      detached: process.platform !== 'win32', windowsHide: true,
    });
    child.stdout.setEncoding('utf8').on('data', output);
    child.stderr.setEncoding('utf8').on('data', chunk => output(chunk, 1));
    const closed = new Promise(resolve => {
      child.once('error', err => { error = err.message; });
      child.once('close', (exit, signal) => {
        job.exitFailed = !!signal || !!exit;
        job.closed = true;
        clearTimeout(job.escalation);
        code = exit ?? undefined;
        if (signal && !job.cancelled) error ??= 'Terminated by ' + signal;
        resolve();
      });
    });
    job.child = child;
    job.pid = child.pid;
    if (job.pid) await processStarted(job.pid);
    await closed;
  } catch (err) {
    error = err.message;
    if (!job.terminal) await killProcess(job, true);
  } finally {
    if (job.terminal) await job.terminal.stop().catch(err => { error ??= err.message; });
    buffer.flush();
    if (hasBegun) for (const kind of ['changed', 'processEnded', ...isActive ? ['inactive'] : []]) tell(job, kind);
    if (job.pid) {
      try { await api.$onDidEndTaskProcess({ id, exitCode: code }); }
      catch (err) { error ??= err.message; }
    }
    job.exitFailed = !!error || !!code;
    job.hasErrors = await problems?.finish();
    if (hasBegun && !background) tell(job, job.hasErrors ? 'problemMatcherFoundErrors' : 'problemMatcherEnded');
    tell(job, 'end');
    if (plan.custom) tell(job, 'customExecutionFinished');
    if (job.cancelled) tell(job, 'terminated');
    if (!error) job.terminal?.tell?.(ended(code, problems?.worst() ?? 0, task.isBackground));
    if (!job.cancelled) job.terminal?.found?.(problems?.count() ?? 0, job.hasErrors, code);
    await notifications;
    try { await api.$OnDidEndTask(execution); }
    finally { send({ op: 'ended', code, error, cancelled: !!job.cancelled }); }
  }
}
