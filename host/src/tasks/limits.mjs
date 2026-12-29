import { say } from '../words.mjs';

const words = ['prompt', 'terminatenewest', 'terminateoldest', 'warn', 'silent'];

export const limitOf = task => Math.max(1, Number(task.runOptions?.instanceLimit) || 1);

/**
 * Which run of a task makes room for a new one, from `runOptions.instancePolicy`.
 * Nothing if the new one does not start.
 */
export async function runToEnd(task, runs, { request, send }) {
  const policy = String(task.runOptions?.instancePolicy).toLowerCase();
  switch (words.includes(policy) ? policy : 'prompt') {
    case 'terminatenewest': return runs.at(-1);
    case 'terminateoldest': return runs[0];
    case 'silent': return;
    case 'warn': return void send({ type: 'message', level: 'warn', text: say('The instance limit for this task has been reached.') });
  }
  const { ok, value } = await request({
    type: 'pick', title: task.name, placeholder: say('Select an instance to terminate'),
    items: runs.map((_, index) => ({ handle: index, label: task.name, description: '#' + (index + 1) })),
  });
  return ok ? runs[value] : undefined;
}
