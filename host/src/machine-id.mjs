// What `env.machineId` gives to extensions: a random text that says nothing
// about the computer. It is made when an extension asks for the first time.
import { randomUUID } from 'node:crypto';
import { mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const valid = /^[\da-f]{64}$/;

export function machineId(dataDir) {
  const file = join(dataDir, 'machine-id');
  const saved = () => {
    try { return readFileSync(file, 'utf8').trim(); } catch { return ''; }
  };
  let id = saved();
  if (valid.test(id)) return id;
  // VS Code's have the same length.
  const fresh = (randomUUID() + randomUUID()).replaceAll('-', '');
  try {
    mkdirSync(dataDir, { recursive: true });
    // Two windows can ask at the same moment.
    writeFileSync(file, fresh + '\n', { flag: id ? 'w' : 'wx' });
  } catch { /* It is only for this window, or another one was faster. */ }
  id = saved();
  return valid.test(id) ? id : fresh;
}

/** The names and dates that extensions can ask for. Nothing is sent anywhere. */
export function identity(dataDir, sessionId = randomUUID() + Date.now()) {
  let id;
  const machine = () => id ??= machineId(dataDir);
  return {
    sessionId, sqmId: '',
    get machineId() { return machine(); },
    get devDeviceId() { return machine(); },
    /** For `env.isNewAppInstall`: a data folder is new for a day. */
    get firstSessionDate() {
      try { return statSync(dataDir).birthtime.toUTCString(); } catch { return ''; }
    },
    /** Another extension host makes it again, so that nothing asks before an extension does. */
    toJSON: () => ({ dataDir, sessionId }),
  };
}
