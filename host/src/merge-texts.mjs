import { keyOf, sideKey } from './texts.mjs';

// The texts that a merge starts from are in no tab, but languages have colors,
// hints and more for them. The window calls them by the name of their editor.
const isInput = id => id.startsWith('more:merge ');

/** Finds such a text by the name of its editor or by its own key. */
export function createMergeTexts(more) {
  const views = new WeakMap();
  const keyFor = id => sideKey(0, 'new', keyOf(more.get(id).uri));
  return key => {
    if (!key) return;
    const id = more.has(key) ? key : more.ids().find(id => isInput(id) && keyFor(id) === key);
    const doc = id && isInput(id) ? more.document(id) : undefined;
    if (!doc) return;
    // Who asks about a text compares it with the one from the beginning.
    const last = views.get(doc);
    if (last?.text === doc.text && last.languageId === doc.languageId) return last;
    const { text, model, languageId, crlf } = doc;
    const view = { path: keyFor(id), uri: more.get(id).uri, version: more.target(id).version, text, model, languageId, crlf, readonly: true, writable: false };
    views.set(doc, view);
    return view;
  };
}
