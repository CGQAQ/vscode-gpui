import { CancellationTokenSource } from 'vs/base/common/cancellation.js';

// Each display layer has an independent request per file. Moving the caret or
// changing focus between split editors must leave both requests alive.
export function editorQueries(docs, send) {
  const pending = new Map();

  function fresh(doc) {
    const current = docs.get(doc.path);
    return current?.version === doc.version && current.languageId === doc.languageId && current.text === doc.text;
  }

  function stop(path) {
    const state = pending.get(path);
    pending.delete(path);
    state?.source.dispose(true);
  }

  return {
    fresh,
    cancel() {
      for (const path of pending.keys()) stop(path);
    },
    dismiss({ session }) {
      for (const [path, state] of pending) if (state.session === session) stop(path);
    },
    invalidate() {
      for (const [path, state] of pending) if (!fresh(state.doc)) stop(path);
    },
    async request(reply, provide) {
      const { session, path, version } = reply;
      const doc = docs.get(path);
      if (!doc || doc.version !== version) return send(reply);
      stop(path);
      const state = { session, doc, source: new CancellationTokenSource() };
      pending.set(path, state);
      try {
        const result = await provide(doc, state.source.token);
        if (result && pending.get(path) === state) Object.assign(reply, result);
      } finally {
        // Complete a live request even if a provider failed. Cancelled
        // receivers have already gone away on the native side.
        if (pending.get(path) === state) {
          pending.delete(path);
          state.source.dispose();
          send(reply);
        }
      }
    },
  };
}
