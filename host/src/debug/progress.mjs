// Long work that a debugger tells about, such as reading symbols. The view shows
// a bar at once. A message follows if the work takes longer than a moment.
const VIEW = 'workbench.view.debug', NOTIFICATION = 15, DELAY = 500;

/** `service` shows the work of extensions as well. `cancel` tells the debugger. */
export class DebugProgress {
  #running = new Map();
  #service;
  #nextId;

  constructor({ service, nextId, name }) {
    this.#service = service;
    this.#nextId = nextId;
    this.name = name;
  }

  start({ progressId, title, message, percentage, cancellable }, cancel) {
    if (progressId === undefined) return;
    this.end(progressId);
    const work = { bar: this.#nextId(), message, percentage, cancel };
    this.#running.set(progressId, work);
    this.#service.$startProgress(work.bar, { location: VIEW, title });
    work.timer = setTimeout(() => {
      work.note = this.#nextId();
      this.#service.$startProgress(work.note, {
        location: NOTIFICATION, title: this.name && title ? this.name + ': ' + title : title, source: this.name, cancellable: cancellable === true,
      });
      this.#report(work);
    }, DELAY);
  }

  update({ progressId, message, percentage }) {
    const work = this.#running.get(progressId);
    if (!work) return;
    // What the debugger leaves out stays as it is.
    work.message = message ?? work.message;
    work.percentage = percentage ?? work.percentage;
    this.#report(work);
  }

  #report(work) {
    if (work.note === undefined) return;
    const { message, percentage } = work, increment = typeof percentage === 'number' ? percentage - (work.told ?? 0) : undefined;
    if (increment !== undefined) work.told = percentage;
    if (message !== undefined || increment !== undefined) this.#service.$progressReport(work.note, { message, increment });
  }

  end(progressId) {
    const work = this.#running.get(progressId);
    if (!work) return;
    this.#running.delete(progressId);
    clearTimeout(work.timer);
    this.#service.$progressEnd(work.bar);
    this.#closeNote(work);
  }

  #closeNote(work) {
    if (work.note !== undefined) this.#service.$progressEnd(work.note);
    work.note = undefined;
  }

  /** The button of a message. The debugger says itself when it has stopped the work. */
  cancel(id) {
    const [progressId, work] = [...this.#running].find(([, work]) => work.note === id) ?? [];
    if (!work) return false;
    this.#closeNote(work);
    work.cancel(progressId);
    return true;
  }

  dispose() {
    for (const progressId of [...this.#running.keys()]) this.end(progressId);
  }
}
