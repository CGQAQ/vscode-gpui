import { isAbsolute } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { score } from 'vs/editor/common/languageSelector.js';

// Requests name a text by its key: a file by its path, everything else by
// its URI. New files without a name are `untitled:Untitled-1`.
export const resourceOf = key => isAbsolute(key) ? URI.file(key) : URI.parse(key, true);
export const keyOf = uri => uri.scheme === 'file' ? uri.fsPath : uri.toString();
export const isUntitled = key => !!key?.startsWith('untitled:');
export const isFile = key => !!key && isAbsolute(key);

/** How well a language filter fits a text. A cell also fits by its notebook. */
export const rank = (selector, doc) => score(selector, doc.uri ?? resourceOf(doc.path), doc.languageId, true,
  doc.notebook?.uri, doc.notebook?.type);

// Finds every open text by its key, whoever owns it. `files` has the texts
// that belong to the editor, `virtual` those that extensions supply.
export function createTexts(files, virtual) {
  const views = new WeakMap();

  // Extensions' documents change in place. What asks about one compares the
  // text that it began with, so every version gets an object of its own.
  function view(doc) {
    if (!doc || doc.expired) return;
    const last = views.get(doc);
    if (last?.version === doc.version && last.languageId === doc.languageId && last.crlf === doc.crlf) return last;
    const { uri, text, version, model, languageId, crlf, writable } = doc;
    const next = {
      path: uri.toString(), text, version, model, languageId, crlf, writable, readonly: !writable,
      get anchor() { return doc.anchor; }, get activePosition() { return doc.activePosition; },
      get secondary() { return doc.secondary; }, get indentation() { return doc.indentation; },
    };
    views.set(doc, next);
    return next;
  }

  const get = key => files.get(key) ?? view(virtual.get(key));
  const shown = () => virtual.shown().map(view).filter(Boolean);
  return {
    get, has: key => !!get(key),
    at: uri => uri?.scheme && get(keyOf(URI.revive(uri))),
    values: () => [...files.values(), ...shown()],
    versions: () => new Map([...files.values(), ...shown()].map(doc => [doc.path, doc.version])),
  };
}
