// Loaded Scripts in Run and Debug. The list costs a question to the debugger,
// so nothing happens before the window shows it.
import { RunOnceScheduler } from 'vs/base/common/async.js';

export function loadedScripts(sessions, publish) {
  let isShown = false;
  const update = new RunOnceScheduler(() => {
    const known = [...sessions.values()].filter(session => !session.stopping && session.loaded.isReady());
    publish({ kind: 'scripts', sessions: known.map(({ id, label, loaded }) => ({ id, name: label, rows: loaded.rows() })) });
  }, 300);

  function changed() {
    if (isShown) update.schedule();
  }

  /** A debugger answers only once its program is there. */
  function look(session) {
    if (isShown && ['paused', 'running'].includes(session.status)) void session.loaded.list();
  }

  return {
    changed, look,
    watch(value) {
      isShown = value;
      if (!value) return update.cancel();
      update.schedule(0);
      for (const session of sessions.values()) look(session);
    },
  };
}
