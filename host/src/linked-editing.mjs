import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { pattern } from './language-rules.mjs';

// Finds the names that belong to the one at the cursor. The editor changes
// them itself while the user types.
export function createLinkedEditing({ ext, docs, activate, providers, send }) {
  const registry = new Map();
  let pending;

  const fresh = doc => {
    const next = docs.get(doc.path);
    return next?.version === doc.version && next.languageId === doc.languageId && next.text === doc.text;
  };

  // Asks one provider after the other until one knows the place.
  async function find(doc, position, token = CancellationToken.None) {
    for (const handle of providers(registry, doc)) {
      try {
        const result = await ext.ExtHostLanguageFeatures.$provideLinkedEditingRanges(
          handle, URI.file(doc.path), position, token);
        if (token.isCancellationRequested || !fresh(doc)) return;
        if (result?.ranges.length && registry.has(handle)) return result;
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
    }
  }

  function dismiss({ session }) {
    if (pending?.session === session) pending.source.cancel();
  }

  async function request({ session, path, version, position }) {
    pending?.source.cancel();
    const { source } = pending = { session, source: new CancellationTokenSource() };
    let result;
    try {
      const doc = docs.get(path);
      if (doc?.version !== version) return;
      await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
      if (source.token.isCancellationRequested || !fresh(doc)) return;
      result = await find(doc, { lineNumber: position.line + 1, column: position.character + 1 }, source.token);
    } finally {
      if (pending?.source === source) pending = undefined;
      if (!source.token.isCancellationRequested) {
        const ranges = (result?.ranges ?? []).map(range => ({
          start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
          end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
        }));
        send({ type: 'linkedEditing', session, ranges, word: pattern(result?.wordPattern) });
      }
      source.dispose();
    }
  }

  const announce = () => send({ type: 'linkedEditingProviders', enabled: registry.size > 0 });
  return {
    request, dismiss, find,
    register(handle, selector) {
      registry.set(handle, selector);
      announce();
    },
    unregister(handle) {
      if (registry.delete(handle)) announce();
    },
  };
}
