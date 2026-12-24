import { lstatSync, realpathSync, unlinkSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { URI } from 'vs/base/common/uri.js';

// Both RPC endpoints live in the same process. The pinned provider service
// calls this before replacing its previous CustomDocumentBackup. Only an
// acknowledged native checkpoint can retire a provider's last good copy.
const writers = new Map();
// Other extension hosts have no writers. They ask the process that has them.
let forward;
export const forwardCheckpoints = ask => { forward = ask; };
const key = (uri, viewType) => JSON.stringify([uri.toString(), viewType]);

export function registerBackupWriter(uri, viewType, write) {
  const id = key(uri, viewType);
  writers.set(id, write);
  return () => {
    if (writers.get(id) === write) writers.delete(id);
  };
}

export async function checkpointCustomBackup(uri, viewType, backupId, destination, retire) {
  if (forward) return forward(uri, viewType, backupId, destination, retire);
  const write = writers.get(key(uri, viewType));
  return !!write && typeof backupId === 'string' && !!backupId && backupId.length <= 16384 && write(backupId, backupId === destination.toString(), retire);
}

// A provider may return any opaque ID, including a URI. Only inspect an ID
// that matched the actual destination at backup time. Refuse symlinks and
// malformed paths instead of treating a bad or inaccessible file as missing.
export function localBackup(draft, storage) {
  const uri = URI.parse(draft.backupId, true);
  const path = uri.fsPath;
  // Code - OSS may use a numbered sibling (1–9) during a host restart.
  const suffix = dirname(dirname(path)).slice(storage.length);
  const root = join(storage + suffix, draft.extension);
  if (!draft.local || (suffix && !/^-[1-9]$/.test(suffix)) ||
      !/^[\w-]+\.[\w-]+$/.test(draft.extension) ||
      URI.file(path).toString() !== draft.backupId || dirname(path) !== root ||
      !/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(basename(path))) {
    throw new Error('Invalid custom editor backup destination');
  }
  try {
    // The configured profile itself may be reached through an alias (for
    // example /var on macOS). No storage subdirectory may redirect elsewhere.
    const profile = URI.file(realpathSync(dirname(dirname(storage)))).fsPath;
    const expected = join(profile, basename(dirname(storage)), basename(storage) + suffix, draft.extension);
    if (URI.file(realpathSync(root)).fsPath !== expected || !lstatSync(path).isFile()) {
      throw new Error('Invalid custom editor backup file');
    }
    return path;
  } catch (error) {
    if (error.code === 'ENOENT') return undefined;
    throw error;
  }
}

// After a restart there is no original provider delete callback.
export function retireRestored(draft, storage, send) {
  if (!draft?.local) return;
  try {
    const path = localBackup(draft, storage);
    if (path) unlinkSync(path);
  } catch (error) {
    if (error.code !== 'ENOENT') send({ type: 'message', level: 'warn', text: 'Could not remove a previous custom editor backup.' });
  }
}
