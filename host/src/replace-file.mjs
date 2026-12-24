import { promises as fs } from 'node:fs';
import { setTimeout as pause } from 'node:timers/promises';

/** Windows refuses to replace a file for as long as another program, like a virus scanner, reads it. */
export async function replaceFile(from, to, rename = fs.rename) {
  for (let wait = 25; ; wait *= 2) {
    try {
      return await rename(from, to);
    } catch (error) {
      if (wait > 1000 || !['EPERM', 'EACCES', 'EBUSY'].includes(error.code)) throw error;
      await pause(wait);
    }
  }
}
