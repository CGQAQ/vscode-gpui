// The steps of a task: lines for the log if somebody wants to know everything,
// with the names of Code - OSS, and how long the task took.
import { say } from '../words.mjs';

const least = 1000;

/** `Task "Build" finished in 2m 5s.` */
export function finishedText(name, ms) {
  const total = Math.round(Math.max(least, ms) / 1000), minutes = Math.floor(total / 60), seconds = total % 60;
  const time = [minutes && minutes + 'm', (seconds || !minutes) && seconds + 's'].filter(Boolean).join(' ');
  return name ? say`Task "${name}" finished in ${time}.` : say`Task finished in ${time}.`;
}

/** Whether a task took long enough to tell somebody who does something else. */
export const isLong = (ms, limit) => limit !== -1 && !(limit > 0 && ms < limit);

/** `finished` hears of the first end of a run or of its first round, and never of a task that somebody stopped. */
export function taskEvents({ log, finished, now = Date.now }) {
  const started = new WeakMap();
  return (job, kind) => {
    log('Task Event kind: ' + kind);
    if (kind === 'start') started.set(job, now());
    if (kind !== 'processEnded' && kind !== 'inactive' || !started.has(job)) return;
    const ms = now() - started.get(job);
    started.delete(job);
    if (!job.cancelled) finished(job.execution.task, ms);
  };
}
