// The results of the last runs, for the next time that the folder is open.
// Like Code - OSS, without messages and output, and marked as outdated.
import { HydratedTestResult } from 'vs/workbench/contrib/testing/common/testResult.js';

const KEY = 'workbench/storedTestResults', REVISION = 1;
const MOST = 32, BYTES = 128 * 1024, DELAY = 500;
const identity = { asCanonicalUri: uri => uri };

export function keptResults({ storage, results }) {
  let timer;

  function save() {
    clearTimeout(timer);
    timer = undefined;
    const list = [];
    let size = 0;
    // The latest one is kept in any case. Others share what is left of the space.
    for (const result of results()) {
      const value = result.toJSON();
      if (!value) continue;
      size += JSON.stringify(value).length;
      if (list.length && size > BYTES) break;
      if (list.push(value) === MOST) break;
    }
    storage.$setValue(false, KEY, { revision: REVISION, results: list });
  }

  return {
    /** The latest one first. */
    read() {
      try {
        const saved = JSON.parse(storage.$initializeExtensionStorage(false, KEY) ?? 'null');
        if (saved?.revision !== REVISION) return [];
        return saved.results.map(value => new HydratedTestResult(identity, value));
      } catch { return []; } // It is damaged. The next run replaces it.
    },
    changed() { timer ??= setTimeout(save, DELAY); },
    stop() { if (timer) save(); },
  };
}
