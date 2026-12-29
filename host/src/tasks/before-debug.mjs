// A task before debugging can fail or take long. This asks what to do then.
import { say } from '../words.mjs';

const DEBUG = 0, OTHER = 1, ABORT = 2, ALWAYS = 3;
const SLOW = 10_000, UNKNOWN = 5000;

/** The words of Code - OSS for a task that went wrong. */
export function failureText(name, { code, errors }) {
  if (errors) return `${errors === 1 ? 'Error exists' : 'Errors exist'} after running preLaunchTask '${name}'.`;
  if (Number.isInteger(code)) return say`The preLaunchTask '${name}' terminated with exit code ${code}.`;
  return say`The preLaunchTask '${name}' terminated.`;
}

// The box "Remember my choice" of VS Code is a button here, for the one choice that is worth it.
const always = { handle: ALWAYS, title: 'Always Debug Anyway' };

/** Whether to start the program after its task failed. */
export async function startsAnyway(name, result, { mode, ask, showProblems, remember, token }) {
  let choice = { debugAnyway: DEBUG, showErrors: OTHER, abort: ABORT }[mode];
  choice ??= await ask('warn', failureText(name, result), result.error, [
    { handle: DEBUG, title: say('&&Debug Anyway') },
    { handle: OTHER, title: say('&&Show Errors') },
    always,
    { handle: ABORT, title: say('Abort'), isCloseAffordance: true },
  ], token);
  if (choice === OTHER) await showProblems();
  if (choice === ALWAYS) await remember();
  return choice === DEBUG || choice === ALWAYS;
}

/** Whether to start the program although nothing can tell if its task is ready, or if there is one. */
export async function startsUntold(text, { known, ask, configure, token }) {
  if (known.has(text)) return true;
  const choice = await ask('error', text, undefined, [
    { handle: DEBUG, title: say('&&Debug Anyway') },
    { handle: OTHER, title: say('Configure Task') },
    always,
    { handle: ABORT, title: say('Cancel'), isCloseAffordance: true },
  ], token);
  if (choice === OTHER) await configure();
  if (choice === ALWAYS) known.add(text);
  return choice === DEBUG || choice === ALWAYS;
}

/** A task in the background can go on for ever. This says so if nothing looks for its first round. */
export function untold(name, isKnown, delay = UNKNOWN) {
  const { promise, resolve } = Promise.withResolvers();
  const timer = setTimeout(() => {
    if (!isKnown()) resolve({ untold: say`The task '${name}' has not exited and doesn't have a 'problemMatcher' defined. Make sure to define a problem matcher for watch tasks.` });
  }, delay);
  return { answer: promise, dispose: () => clearTimeout(timer) };
}

/**
 * Tell in the status bar that a task takes long. The answer is there once the
 * user chose something, which can be never.
 */
export function slowTask(name, { progress, id, request, source, delay = SLOW }) {
  const title = say`Waiting for preLaunchTask '${name}'...`;
  const { promise, resolve } = Promise.withResolvers();
  let isShown = false, isOpen = false;
  const timer = setTimeout(() => {
    isShown = true;
    progress.$startProgress(id, { title, cancellable: true });
  }, delay);
  return {
    id, answer: promise,
    /** The button beside the text was clicked. */
    async choose() {
      if (isOpen) return;
      isOpen = true;
      const items = [say('Debug Anyway'), say('Configure Task'), say('Abort')].map((label, handle) => ({ label, handle }));
      const { ok, value } = await request({ type: 'pick', title, placeholder: 'Choose what to do', items }, source.token);
      isOpen = false;
      if (ok && [DEBUG, OTHER, ABORT].includes(value)) {
        resolve({ starts: value === DEBUG, configures: value === OTHER });
      }
    },
    dispose() {
      clearTimeout(timer);
      if (isShown) progress.$progressEnd(id);
      source.dispose(true);
    },
  };
}
