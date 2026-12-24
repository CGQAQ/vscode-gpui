// Backups of custom editors only replace the last ones once the workbench has
// saved where they are. Both sides agree on this without the private protocol.
import { URI } from 'vs/base/common/uri.js';
import { checkpointCustomBackup, forwardCheckpoints } from '../custom-backups.mjs';

/** The side of an extension host that is not the first one. */
export function askBackups(post) {
  const open = new Map();
  let last = 0;
  forwardCheckpoints((uri, viewType, backupId, destination, retire) => new Promise(done => {
    const id = ++last, key = JSON.stringify([uri.toString(), viewType]);
    // An editor only ever has one good copy.
    for (const [old, entry] of open) if (entry.key === key) open.delete(old);
    open.set(id, { key, done, retire });
    post({ type: 'checkpoint', id, uri: uri.toString(), viewType, backupId, destination: destination.toString() });
  }));
  return ({ type, id, saved }) => {
    const entry = open.get(id);
    if (type === 'checkpointed') entry?.done(saved);
    if (type !== 'retire') return;
    open.delete(id);
    entry?.retire();
  };
}

/** The side of the workbench. */
export async function answerBackup({ id, uri, viewType, backupId, destination }, reply) {
  let saved = false;
  try {
    saved = await checkpointCustomBackup(URI.parse(uri), viewType, backupId, URI.parse(destination), () => reply({ type: 'retire', id }));
  } finally { reply({ type: 'checkpointed', id, saved }); }
}
