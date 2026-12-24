import { mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import inspector from 'node:inspector';
import { Session } from 'node:inspector/promises';
import { pathToFileURL } from 'node:url';
import { Worker } from 'node:worker_threads';

const plain = url => {
  try { url = decodeURIComponent(url); } catch { /* Keep the original text. */ }
  return process.platform === 'win32' ? url.toLowerCase() : url;
};

/** Node names a module after its real place, not after a link to it. */
function places(path) {
  try { return [...new Set([path, realpathSync(path)])]; } catch { return [path]; }
}

/**
 * What each extension took, in microseconds, with the names of Code - OSS for
 * the rest: "program", "gc" and "self". What an extension calls counts for it.
 */
export function shares({ nodes, samples = [], timeDeltas = [] }, extensions) {
  const roots = extensions.filter(e => e.extensionLocation?.scheme === 'file')
    .flatMap(e => places(e.extensionLocation.fsPath).map(path => [plain(pathToFileURL(path).href) + '/', e.identifier.value]))
    .sort(([a], [b]) => b.length - a.length);
  const known = new Map(nodes.map(node => [node.id, node]));
  const owners = new Map();
  const visit = [[nodes[0], undefined]];
  while (visit.length) {
    let [node, owner] = visit.pop();
    const { functionName, url } = node.callFrame;
    if (!owner) {
      if (functionName === '(program)') owner = 'program';
      else if (functionName === '(garbage collector)') owner = 'gc';
      else if (functionName !== '(root)' && functionName !== '(idle)') owner = 'self';
    }
    if (owner === 'self' && url) {
      const place = plain(url);
      owner = roots.find(([root]) => place.startsWith(root))?.[1] ?? owner;
    }
    owners.set(node.id, owner);
    for (const id of node.children ?? []) if (known.has(id)) visit.push([known.get(id), owner]);
  }
  const totals = {};
  samples.forEach((id, i) => {
    const owner = owners.get(id);
    if (owner) totals[owner] = (totals[owner] ?? 0) + Math.max(0, timeDeltas[i] ?? 0);
  });
  return totals;
}

/** Records what the extension host does, on request or when it stands still. */
export function createProfiler({ extensions, folder, send, log, stuck, timing = {} }) {
  const { patience = 3000, longest = 5000, step = 1000 } = timing;
  let session, profile, started, beat, worker;
  // Whether the user recorded the last profile. A frozen host leaves it alone.
  let own = false;
  const shared = new SharedArrayBuffer(8), beats = new Int32Array(shared);

  async function start() {
    if (session) return;
    session = new Session();
    try {
      session.connect();
      await session.post('Profiler.enable');
      await session.post('Profiler.start');
      started = Date.now();
      send({ type: 'hostProfile', state: 'running' });
    } catch (error) {
      session.disconnect();
      session = undefined;
      send({ type: 'hostProfile', state: 'none', error: error.message });
    }
  }

  async function stop() {
    if (!session) return;
    const running = session;
    session = undefined;
    try {
      ({ profile } = await running.post('Profiler.stop'));
      own = true;
      send({ type: 'hostProfile', state: 'none', took: Date.now() - started, shares: shares(profile, extensions) });
    } catch (error) {
      send({ type: 'hostProfile', state: 'none', error: error.message });
    }
    running.disconnect();
  }

  function save(path) {
    if (!profile) return;
    try {
      writeFileSync(path, JSON.stringify(profile, null, '\t'));
      send({ type: 'hostProfile', state: session ? 'running' : 'none', saved: path });
    } catch (error) {
      send({ type: 'hostProfile', state: session ? 'running' : 'none', error: error.message });
    }
  }

  // The debugger may stay connected for as long as this process runs.
  function inspect(on) {
    try {
      if (!on) inspector.close();
      else if (!inspector.url()) inspector.open(0, '127.0.0.1');
      Atomics.store(beats, 1, on ? 1 : 0);
      send({ type: 'hostInspector', address: on ? new URL(inspector.url()).host : undefined });
    } catch (error) {
      send({ type: 'hostInspector', error: error.message });
    }
  }

  /** The host moves again, or the longest record has ended. */
  function blame({ path, took }) {
    let found;
    try { found = JSON.parse(readFileSync(path, 'utf8')); } catch { return; }
    const totals = shares(found, extensions);
    const all = Object.values(totals).reduce((sum, value) => sum + value, 0);
    const [id, most] = Object.entries(totals).sort(([, a], [, b]) => b - a)[0] ?? [];
    const extension = extensions.find(e => e.identifier.value === id);
    // Everything else is the host itself, or a computer that slept.
    if (!extension) return rmSync(path, { force: true });
    const percent = Math.round(most / all * 100);
    log(`The extension host did not respond. '${id}' took ${percent}% of ${Math.round(all / 1000)} ms, saved PROFILE here: '${path}'`);
    stuck(id, took);
    if (!own) {
      profile = found;
      send({ type: 'hostProfile', state: session ? 'running' : 'none', shares: totals, file: path });
    }
    send({ type: 'hostStuck', id, name: extension.displayName || extension.name, percent, took });
  }

  /** Also ends this process, at the latest `grace` ms after the one that started it. */
  function watch({ always = false, grace = 6000 } = {}) {
    if (worker || !always && !extensions.some(e => !e.isBuiltin && (e.main || e.browser))) return;
    try { mkdirSync(folder, { recursive: true }); } catch (error) { return log(error.message); }
    // A debugger can stop the host for as long as it wants.
    if (inspector.url()) Atomics.store(beats, 1, 1);
    beat = setInterval(() => Atomics.add(beats, 0, 1), step / 2).unref();
    worker = new Worker(WATCHDOG, {
      eval: true, workerData: { shared, folder, patience, longest, step, parent: process.ppid, grace },
      resourceLimits: { maxOldGenerationSizeMb: 64 },
    });
    worker.on('message', blame);
    worker.on('error', error => log(error.message));
    worker.unref();
  }

  return {
    watch,
    async action({ op, path }) {
      switch (op) {
        case 'start': return start();
        case 'stop': return stop();
        case 'save': return save(path);
        case 'inspect': return inspect(true);
        case 'closeInspector': return inspect(false);
      }
    },
    /** From now on, only the end of the app matters. */
    rest() { Atomics.store(beats, 1, 1); },
    dispose() {
      clearInterval(beat);
      return worker?.terminate();
    },
  };
}
