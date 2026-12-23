// A task before debugging can fail or take long. This asks what to do then.
const DEBUG = 0, OTHER = 1, ABORT = 2;
const SLOW = 10_000;

/** The words of Code - OSS for a task that went wrong. */
export function failureText(name, { code, hasErrors }) {
  if (hasErrors) return `Errors exist after running preLaunchTask '${name}'.`;
  if (Number.isInteger(code)) return `The preLaunchTask '${name}' terminated with exit code ${code}.`;
  return `The preLaunchTask '${name}' terminated.`;
}

/** Whether to start the program after its task failed. */
export async function startsAnyway(name, result, { mode, ask, showProblems, token }) {
  let choice = { debugAnyway: DEBUG, showErrors: OTHER, abort: ABORT }[mode];
  choice ??= await ask('warn', failureText(name, result), result.error, [
    { handle: DEBUG, title: '&&Debug Anyway' },
    { handle: OTHER, title: '&&Show Errors' },
    { handle: ABORT, title: 'Abort', isCloseAffordance: true },
  ], token);
  if (choice === OTHER) await showProblems();
  return choice === DEBUG;
}

/**
 * Tell in the status bar that a task takes long. The answer is there once the
 * user chose something, which can be never.
 */
export function slowTask(name, { progress, id, request, source, delay = SLOW }) {
  const title = `Waiting for preLaunchTask '${name}'...`;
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
      const items = ['Debug Anyway', 'Configure Task', 'Abort'].map((label, handle) => ({ label, handle }));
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
