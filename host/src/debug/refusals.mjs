// Why debugging did not start. Code - OSS tells it in a dialog, with buttons
// for what may help, and the start is over without an error.
import { formatPII } from 'vs/workbench/contrib/debug/common/debugUtils.js';
import { say } from '../words.mjs';

/** Debugging can't start, and only the user can change that. */
export class Refusal extends Error {
  /**
   * `missing` is a type without a debugger, and `link` a help page of the
   * adapter. Without `isListed`, launch.json doesn't have the configuration.
   * `after` runs when the dialog is closed. Some adapters tell the user
   * themselves (`isTold`).
   */
  constructor(message, { missing, link, isListed = true, after, isTold = false } = {}) {
    super(message);
    Object.assign(this, { missing, link, isListed, after, isTold });
  }
}

/** The answer of an adapter that could not do something. */
export function failureOf({ command, message, body }) {
  const { format, variables, url, urlLabel, showUser } = body?.error ?? {};
  const text = typeof format === 'string' && format ? formatPII(format, false, variables) : message || say`${command} failed`;
  const link = typeof url === 'string' && url ? { url, title: urlLabel || say('More Info') } : undefined;
  return Object.assign(new Error(text), { showUser, link });
}

/** Do something that starts a program. If it can't start, the user hears why, and the answer is `false`. */
export function refusals({ ask, execute, openLink }) {
  async function tell({ message, missing, link, isListed, after }) {
    const buttons = [];
    if (missing) {
      buttons.push({ title: say`Install ${missing} Extension`, run: () => execute('debug.installAdditionalDebuggers', [missing]) });
    }
    if (link) buttons.push({ title: link.title, run: () => openLink(link.url) });
    // A command of the adapter helps better than the file.
    if (isListed && !link?.url.startsWith('command:')) {
      buttons.push({ title: "Open 'launch.json'", run: () => execute('workbench.action.debug.configure', []) });
    }
    const chosen = await ask('error', message, undefined, buttons.map(({ title }, handle) => ({ title, handle })));
    await buttons[chosen]?.run();
    await after?.();
  }

  return async work => {
    try {
      return await work();
    } catch (error) {
      if (!(error instanceof Refusal)) throw error;
      if (!error.isTold) await tell(error);
      return false;
    }
  };
}
