// What the list of terminals says about a task, as in `taskTerminalStatus.ts`
// of Code - OSS. Problems have the numbers of its markers: 8 for an error, 4
// for a warning and 2 for an info.
const named = new Map([[8, 'errors'], [4, 'warnings'], [2, 'infos']]);

export const running = { state: 'running' };

/** A task that watches files waits for the next change. */
export function waiting({ found, worst }) {
  const state = found ? named.get(worst) : 'succeeded';
  return state ? { state, waits: true } : {};
}

export function ended(code, worst, background) {
  if (code === 0 && worst < 4) return background ? {} : { state: 'succeeded' };
  const state = code ? 'errors' : named.get(worst);
  return state ? { state } : {};
}
