import { mkdirSync } from 'node:fs';
import { dirname } from 'node:path';
import { profileFile, replaceState } from './profile-files.mjs';

export const resetChoice = 'files.participants.resetChoice';

// Whether changes that extensions add to a moved or new file are applied
// without a question. Other windows can change the answer, so it is read anew.
export function createFileChoice(path) {
  return {
    keeps() {
      try { return JSON.parse(profileFile(path).text ?? '{}').apply === true; } catch { return false; }
    },
    keep(apply) {
      mkdirSync(dirname(path), { recursive: true });
      replaceState(path, apply ? { apply } : {});
    },
  };
}
