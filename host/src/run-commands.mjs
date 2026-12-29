// `runCommands` for extensions and links. A key runs its list in the window.
import { say } from './words.mjs';

const wrong = say("'runCommands' has received an argument with incorrect type. Please, review the argument passed to the command.");
const empty = say("'runCommands' has not received commands to run. Did you forget to pass commands in the 'runCommands' argument?");

export const RUN = 'runCommands';

/** Run one command after the other until one of them fails. */
export async function runCommands(arg, { execute, message }) {
  const steps = arg?.commands;
  if (!Array.isArray(steps) || !steps.every(step => typeof step === 'string' || typeof step?.command === 'string')) {
    return message('error', wrong);
  }
  if (!steps.length) return message('warn', empty);
  try {
    for (const step of steps) {
      const { command, args } = typeof step === 'string' ? { command: step } : step;
      await execute(command, args === undefined ? [] : [args].flat(1));
    }
  } catch (error) {
    message('error', error?.message ?? String(error));
  }
}
