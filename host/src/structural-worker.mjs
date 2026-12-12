import { parentPort, workerData } from 'node:worker_threads';
import { DefaultLinesDiffComputer } from 'vs/editor/common/diff/defaultLinesDiffComputer/defaultLinesDiffComputer.js';

const { original, modified, options } = workerData;
const diff = new DefaultLinesDiffComputer().computeDiff(original.split('\n'), modified.split('\n'), options);
// Convert before structured cloning drops the range mapping prototypes.
parentPort.postMessage({
  quitEarly: diff.hitTimeout,
  changes: diff.changes.map(change => ({ innerChanges: change.innerChanges ?? [change.toRangeMapping()] })),
});
