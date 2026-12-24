// What one edit of an extension does to files is one step for Undo in Explorer.
import { AsyncLocalStorage } from 'node:async_hooks';

const edits = new AsyncLocalStorage();
let last = 0;

/** The number that the window gets for the edit that goes on here, if there is one. */
export function wholeEdit() {
  const edit = edits.getStore();
  return edit?.open ? edit.id : undefined;
}

/** An edit inside of another one is a part of it. */
export async function asOneStep(run) {
  if (wholeEdit()) return run();
  const edit = { id: ++last, open: true };
  try { return await edits.run(edit, run); } finally { edit.open = false; }
}

/** Explorer has the steps of this edit. It gets those of later parts as well,
 * because Undo has to go through all of them backwards. */
export function keepInExplorer() { edits.getStore().explorer = true; }
export const isInExplorer = () => !!wholeEdit() && !!edits.getStore().explorer;

/** Calls listeners of extensions. What they do by themselves is no part of the edit. */
export const apart = run => edits.exit(run);
