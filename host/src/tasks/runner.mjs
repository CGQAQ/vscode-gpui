import { spawn } from 'node:child_process';
import { stripVTControlCharacters } from 'node:util';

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

// Each execution has its own process group so Stop reaches both
// the shell and its child processes. Never signal the workbench's own group.
export function stop(job, force = false) {
  if (!job) return;
  job.cancelled = true;
  if (job.terminal) return job.terminal.stop();
  killProcess(job, force);
}

function killProcess(job, force) {
  if (!job.pid || job.closed) return;
  try {
    process.kill(process.platform === 'win32' ? job.pid : -job.pid, force ? 'SIGKILL' : 'SIGTERM');
  } catch (error) {
    if (error.code !== 'ESRCH') throw error;
  }
  if (!force && !job.escalation) job.escalation = setTimeout(() => killProcess(job, true), 500);
}

export async function run(job, api, send, terminals) {
  const { execution, plan } = job;
  const { id, task } = execution;
  const buffer = outputBuffer(send);
  const problems = job.matchers(task, plan.cwd);
  function output(chunk, stream = 0) {
    buffer.append(chunk);
    problems?.append(chunk, stream);
  }
  let code;
  let error;
  send({ op: 'started', name: task.name });
  try {
    await api.$onWillStartTask(id);
    if (plan.custom) job.terminal = await terminals.task(task.name, output);
    await api.$onDidStartTask(execution, job.terminal?.id ?? -1, task.definition);
    if (job.cancelled) return;
    if (job.terminal) {
      code = await job.terminal.run();
      return;
    }
    const child = spawn(plan.executable, plan.args, {
      cwd: plan.cwd, env: plan.env, stdio: ['ignore', 'pipe', 'pipe'],
      detached: process.platform !== 'win32',
    });
    child.stdout.setEncoding('utf8').on('data', output);
    child.stderr.setEncoding('utf8').on('data', chunk => output(chunk, 1));
    const closed = new Promise(resolve => {
      child.once('error', err => { error = err.message; });
      child.once('close', (exit, signal) => {
        job.closed = true;
        clearTimeout(job.escalation);
        code = exit ?? undefined;
        if (signal && !job.cancelled) error ??= 'Terminated by ' + signal;
        resolve();
      });
    });
    job.pid = child.pid;
    if (job.pid) await api.$onDidStartTaskProcess({ id, processId: job.pid });
    await closed;
    buffer.flush();
    if (job.pid) await api.$onDidEndTaskProcess({ id, exitCode: code });
  } catch (err) {
    error = err.message;
    if (!job.terminal) killProcess(job, true);
  } finally {
    if (job.terminal) await job.terminal.stop().catch(err => { error ??= err.message; });
    buffer.flush();
    job.hasErrors = problems?.finish();
    try { await api.$OnDidEndTask(execution); }
    finally { send({ op: 'ended', code, error, cancelled: !!job.cancelled }); }
  }
}
