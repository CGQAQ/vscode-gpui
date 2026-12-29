// DAP thread IDs are scoped to the adapter. Keep event state separate
// from directory lookups: a slow threads response must never undo a resume.
import { say } from '../words.mjs';

const MAX_THREADS = 1024;
const valid = id => Number.isSafeInteger(id);

export class Threads {
  #session;
  #names = new Map();
  #generation = 0;
  #allStopped = false;
  #revision = 0;
  #pending;
  stops = new Map();

  constructor(session) { this.#session = session; }

  #remember(id, name) {
    if (!valid(id) || (this.#names.size >= MAX_THREADS && !this.#names.has(id))) return;
    const label = typeof name === 'string' && name.trim() ? name.slice(0, 256) : this.#names.get(id);
    this.#names.set(id, label || 'Thread ' + id);
  }

  publish(selected, singleThread) {
    const rows = [];
    for (const [id, name] of this.#names) {
      const stop = this.stops.get(id);
      rows.push({ id, name, paused: !!stop, reason: stop?.words, menu: this.#session.menus.thread(!!stop) });
    }
    this.#session.publish({
      kind: 'threads', session: this.#session.id, revision: ++this.#revision, selected, singleThread,
      stepBack: this.#session.supportsStepBack, ends: this.#session.endsThreads, rows,
    });
  }

  accepts(id, revision) {
    return this.#revision === revision && this.#names.has(id);
  }

  get size() { return this.#names.size; }
  ids() { return this.#names.keys(); }
  get first() { return this.#names.keys().next().value; }
  get firstPaused() { return this.stops.keys().next().value; }
  get firstRunning() { return [...this.#names.keys()].find(id => !this.stops.has(id)); }
  get multiple() { return this.#names.size > 1; }

  // Collapse bursts of thread creation into one in-flight request and a
  // trailing refresh. A start/exit while waiting invalidates the old list.
  refresh() {
    this.#generation++;
    const generation = this.#generation;
    this.#pending ??= this.#fetch().finally(() => { this.#pending = undefined; });
    return this.#pending.then(changed => changed && generation === this.#generation);
  }

  async #fetch() {
    while (!this.#session.stopping) {
      const generation = this.#generation;
      const response = await this.#session.request('threads', {}, 5000).catch(() => undefined);
      if (this.#session.stopping) return;
      if (generation !== this.#generation) continue;
      if (!Array.isArray(response?.threads)) return;
      // Keep an explicitly stopped thread even if the adapter's directory
      // lags the event. Only continued or exited retires its stop.
      const old = this.#names;
      this.#names = new Map();
      for (const id of this.stops.keys()) this.#remember(id, old.get(id));
      for (const row of response.threads.slice(0, MAX_THREADS)) this.#remember(row?.id, row?.name);
      if (this.#allStopped) this.#pauseOthers();
      return old.size !== this.#names.size || [...old].some(([id, name]) => this.#names.get(id) !== name);
    }
  }

  #pauseOthers() {
    for (const id of this.#names.keys()) {
      if (!this.stops.has(id)) this.stops.set(id, { reason: 'Paused', words: say('Paused') });
    }
  }

  stopped(id, stop, all) {
    if (!valid(id)) return;
    if (this.#names.size >= MAX_THREADS && !this.#names.has(id)) {
      const drop = this.firstRunning ?? this.first;
      this.stops.delete(drop);
      this.#names.delete(drop);
    }
    this.#remember(id);
    this.stops.set(id, stop);
    if (all) {
      this.#allStopped = true;
      this.#pauseOthers();
    }
  }

  changed({ reason, threadId }) {
    if (reason === 'exited') {
      this.#names.delete(threadId);
      this.stops.delete(threadId);
    } else if (reason === 'started') {
      this.#allStopped = false;
      this.#remember(threadId);
    }
  }

  continued(id, all, before) {
    this.#allStopped = false;
    if (!all) this.stops.delete(id);
    else if (!before) this.stops.clear();
    else for (const [other, stop] of before) {
      if (this.stops.get(other) === stop) this.stops.delete(other);
    }
  }
}
