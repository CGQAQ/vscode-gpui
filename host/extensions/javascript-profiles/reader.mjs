// Reads a file in a thread of its own, since a big one takes seconds. A
// snapshot stays there and answers questions about its objects.
import { readFile, stat } from 'node:fs/promises';
import { parentPort, workerData } from 'node:worker_threads';
import { readProfile } from './model.mjs';
import { Snapshot } from './snapshot.mjs';

// The longest text that V8 can have.
const MOST = 0x1fffffe8;

let snapshot;

async function read({ path, kind }) {
  if ((await stat(path)).size > MOST) throw new Error('This file is too big to be shown here. Chrome and Edge can load it on the page Memory of their developer tools.');
  const text = await readFile(path, 'utf8');
  if (kind !== 'snapshot') return readProfile(text);
  snapshot = new Snapshot(text);
  return snapshot.overview();
}

parentPort.on('message', ({ request, what, of, from }) => {
  const rows = { objects: () => snapshot.objects(of, from), content: () => snapshot.content(of, from), holders: () => snapshot.holders(of, from) };
  parentPort.postMessage({ request, ...rows[what]() });
});
read(workerData).then(model => parentPort.postMessage({ model }), error => parentPort.postMessage({ error: error.message }));
