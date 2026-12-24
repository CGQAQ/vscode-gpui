// What the pages of views save with `setState`. VS Code keeps it for each
// workspace, so that a view looks the same after the next start.
const place = viewId => 'webviewView.' + viewId;

export function createViewStates({ storage, log }) {
  const states = new Map();
  const changed = new Set();
  let timer;

  function get(viewId) {
    if (!states.has(viewId)) {
      let state;
      try { state = JSON.parse(storage.$initializeExtensionStorage(false, place(viewId)) ?? '{}').webviewState; }
      catch (error) { log('Could not read the state of the view ' + viewId + '. ' + error.message); }
      states.set(viewId, typeof state === 'string' ? state : undefined);
    }
    return states.get(viewId);
  }

  function store() {
    clearTimeout(timer);
    timer = undefined;
    for (const viewId of changed) {
      try { storage.$setValue(false, place(viewId), { webviewState: states.get(viewId) }); }
      catch (error) { log('Could not store the state of the view ' + viewId + '. ' + error.message); }
    }
    changed.clear();
  }

  return {
    get, store,
    /** The same for the extension, which gets no text. */
    value(viewId) {
      try { return JSON.parse(get(viewId)); } catch { /* There is none yet. */ }
    },
    set(viewId, state) {
      if (get(viewId) === state) return;
      states.set(viewId, state);
      changed.add(viewId);
      timer ??= setTimeout(store, 1000).unref();
    },
  };
}
