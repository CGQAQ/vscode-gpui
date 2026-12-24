import { CancellationTokenSource } from 'vs/base/common/cancellation.js';

// Each display layer has an independent request per file. Moving the caret or
// changing focus between split editors must leave both requests alive.
// An editor in another window passes its number as `view`, because the main
// window can ask about the same file.
export function editorQueries(docs, send) {
  const pending = new Map();

  function fresh(doc) {
    const current = docs.get(doc.path);
    return current?.version === doc.version && current.languageId === doc.languageId && current.text === doc.text;
  }

  function stop(key) {
    const state = pending.get(key);
    pending.delete(key);
    state?.source.dispose(true);
  }

  return {
    fresh,
    cancel() {
      for (const key of pending.keys()) stop(key);
    },
    dismiss({ session }) {
      for (const [key, state] of pending) if (state.session === session) stop(key);
    },
    invalidate() {
      for (const [key, state] of pending) if (!fresh(state.doc)) stop(key);
    },
    async request(reply, provide, view) {
      const { session, path, version } = reply;
      const doc = docs.get(path);
      if (!doc || doc.version !== version) return send(reply);
      const key = view == null ? path : `${path}\n${view}`;
      stop(key);
      const state = { session, doc, source: new CancellationTokenSource() };
      pending.set(key, state);
      try {
        const result = await provide(doc, state.source.token);
        if (result && pending.get(key) === state) Object.assign(reply, result);
      } finally {
        // Complete a live request even if a provider failed. Cancelled
        // receivers have already gone away on the native side.
        if (pending.get(key) === state) {
          pending.delete(key);
          state.source.dispose();
          send(reply);
        }
      }
    },
  };
}
