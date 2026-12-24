// Runs beside the extension host. When the host has not moved for a while, it
// records what keeps it busy: only another thread can do that.
const { parentPort, workerData } = require('node:worker_threads');
const { Session } = require('node:inspector/promises');
const { writeFileSync } = require('node:fs');
const { join } = require('node:path');

const { shared, folder, patience, longest, step, parent, grace } = workerData;
// How often the host moved, and whether a debugger can attach to it.
const beats = new Int32Array(shared);
let last = -1, still = 0, session, since = 0, blocked = false, alone = 0;

async function start() {
  since = Date.now();
  const started = new Session();
  session = started;
  try {
    started.connectToMainThread();
    await started.post('Profiler.enable');
    await started.post('Profiler.start');
    // The engine does not name a loop that it optimized before the start.
    // Counting calls for a moment makes it drop such code.
    await started.post('Profiler.startPreciseCoverage', { callCount: true });
    await started.post('Profiler.stopPreciseCoverage');
  } catch {
    started.disconnect();
    if (session === started) session = undefined;
  }
}

async function stop() {
  const running = session, took = Date.now() - since + patience;
  session = undefined;
  try {
    const { profile } = await running.post('Profiler.stop');
    const path = join(folder, 'exthost-' + Math.random().toString(16).slice(2, 8) + '.cpuprofile');
    writeFileSync(path, JSON.stringify(profile));
    parentPort.postMessage({ path, took });
  } catch { /* The host may be gone, or somebody else records already. */ }
  running.disconnect();
}

// A host that stands still doesn't notice that the process it belongs to is gone.
function orphan() {
  try { return !process.kill(parent, 0); } catch (error) { return error.code === 'ESRCH'; }
}

setInterval(() => {
  alone = orphan() ? alone || Date.now() : 0;
  if (alone && Date.now() - alone >= grace) process.kill(process.pid, 'SIGKILL');
  const now = Atomics.load(beats, 0);
  still = now === last && !Atomics.load(beats, 1) ? still + step : 0;
  last = now;
  if (!still) blocked = false;
  // One record for each time that the host stands still.
  if (still >= patience && !session && !blocked) {
    blocked = true;
    void start();
  } else if (session && (!still || Date.now() - since >= longest)) void stop();
}, step);
