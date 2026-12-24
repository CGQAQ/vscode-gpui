// Find the cells of two notebooks that belong together, with VS Code's own
// code. Long cells take time, so this does not run beside the extensions.
import { createHash } from 'node:crypto';
import { parentPort, workerData } from 'node:worker_threads';
import { LcsDiff } from 'vs/base/common/diff/diff.js';
import { computeDiff } from 'vs/workbench/contrib/notebook/common/notebookDiff.js';
import { NotebookWorker } from 'vs/workbench/contrib/notebook/common/services/notebookWebWorker.js';

const { sides, quick } = workerData;

/** Two cells that changed places are one that is gone and one that is new. */
function untangle(changes, before, after) {
  for (let i = 0; i < changes.length - 1; i++) {
    const [now, next] = [changes[i], changes[i + 1]];
    const { originalStart: x, modifiedStart: y } = now;
    if (now.originalLength === 1 && now.modifiedLength === 0 && next.originalStart === x + 2 && next.originalLength === 0
      && next.modifiedStart === y + 1 && next.modifiedLength === 1
      && before[x].getHashValue() === after[y + 1].getHashValue() && before[x + 1].getHashValue() === after[y].getHashValue()) {
      Object.assign(now, { originalLength: 0, modifiedLength: 1 });
      Object.assign(next, { originalStart: x + 1, originalLength: 1, modifiedStart: y + 2, modifiedLength: 0 });
      i++;
    }
  }
}

async function compare() {
  const worker = new NotebookWorker();
  const names = ['compared:/before', 'compared:/after'];
  const models = sides.map((cells, side) => {
    worker.$acceptNewModel(names[side], {}, {}, cells);
    const keys = cells.map(({ handle, url, internalMetadata, ...rest }) =>
      createHash('sha256').update(JSON.stringify(rest)).digest('base64'));
    return { cells: cells.map(({ cellKind }, index) => ({ cellKind, key: keys[index],
      getHashValue: () => keys[index], equal: other => other.key === keys[index] })) };
  });
  const sequence = ({ cells }) => ({ getElements: () => cells.map(cell => cell.key) });
  const cellsDiff = quick ? new LcsDiff(...models.map(sequence)).ComputeDiff(false)
    : (await worker.$computeDiff(...names)).cellsDiff;
  untangle(cellsDiff.changes, models[0].cells, models[1].cells);
  return computeDiff(...models, { cellsDiff }).cellDiffInfo;
}

// A rejection ends the worker with an error, which the host sees.
void compare().then(found => parentPort.postMessage(found));
