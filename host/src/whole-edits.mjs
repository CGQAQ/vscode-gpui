// What one edit of an extension does to files is one step for Undo in Explorer.
import { AsyncLocalStorage } from 'node:async_hooks';

const edits = new AsyncLocalStorage();
// The window still knows the numbers from before a restart of extensions.
let last = Date.now() * 1000;

/** The number that the window gets for the edit that goes on here, if there is one. */
export function wholeEdit() {
  const edit = edits.getStore();
  return edit?.open ? edit.id : undefined;
}

/** An edit inside of another one is a part of it. */
export async function asOneStep(run, send) {
  if (wholeEdit()) return run();
  const edit = { id: ++last, open: true }, tell = op => send({ type: 'editGroup', op, group: edit.id });
  tell('open');
  try { return await edits.run(edit, run); } finally {
    edit.open = false;
    tell('close');
  }
}

/** Sends something that can be a part of the edit that goes on here. */
export function sendPart(send, event) {
  const group = wholeEdit();
  if (!group) return send(event);
  send({ type: 'editGroup', op: 'part', group });
  send(event);
  send({ type: 'editGroup', op: 'part', group: 0 });
}

/** Explorer has the steps of this edit. It gets those of later parts as well,
 * because Undo has to go through all of them backwards. */
export function keepInExplorer() { edits.getStore().explorer = true; }
export const isInExplorer = () => !!wholeEdit() && !!edits.getStore().explorer;

/** Calls listeners of extensions. What they do by themselves is no part of the edit. */
export const apart = run => edits.exit(run);
