import fs from 'node:fs';
import { setTimeout as pause } from 'node:timers/promises';

const isBusy = error => ['EPERM', 'EACCES', 'EBUSY'].includes(error.code);

/** Windows refuses to replace a file for as long as another program, like a virus scanner, reads it. */
export async function replaceFile(from, to, rename = fs.promises.rename) {
  for (let wait = 25; ; wait *= 2) {
    try {
      return await rename(from, to);
    } catch (error) {
      if (wait > 1000 || !isBusy(error)) throw error;
      await pause(wait);
    }
  }
}

/** The same for small files where nothing else may happen in between. Tries for half a second. */
export function replaceFileSync(from, to, rename = fs.renameSync) {
  const still = process.platform === 'win32' && new Int32Array(new SharedArrayBuffer(4));
  for (let wait = 4; ; wait *= 2) {
    try {
      return rename(from, to);
    } catch (error) {
      if (!still || wait > 256 || !isBusy(error)) throw error;
      Atomics.wait(still, 0, 0, wait);
    }
  }
}
