import { parentPort, workerData } from 'node:worker_threads';
import { DefaultLinesDiffComputer } from 'vs/editor/common/diff/defaultLinesDiffComputer/defaultLinesDiffComputer.js';

const { original, modified, options, documentDiff } = workerData;
const left = original.split(/\r\n?|\n/), right = modified.split(/\r\n?|\n/);
const diff = new DefaultLinesDiffComputer().computeDiff(left, right, options);
if (documentDiff) {
  // Matching lines with ignored whitespace need not be literally identical.
  // The upstream main-thread actor converts these ranges to the wire DTO.
  parentPort.postMessage({
    identical: !diff.changes.length && left.length === right.length && left.every((line, i) => line === right[i]),
    quitEarly: diff.hitTimeout, changes: diff.changes, moves: diff.moves,
  });
} else {
  // Convert before structured cloning drops the range mapping prototypes.
  parentPort.postMessage({
    quitEarly: diff.hitTimeout,
    changes: diff.changes.map(change => ({ innerChanges: change.innerChanges ?? [change.toRangeMapping()] })),
  });
}
