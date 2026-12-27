import { isAbsolute } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { score } from 'vs/editor/common/languageSelector.js';
import { isAddress } from './remote/authorities.mjs';

// Requests name a text by its key: a file by its path, everything else by
// its URI. New files without a name are `untitled:Untitled-1`. Each side of a
// comparison has a key of its own, since its text can also be in an editor.
const side = /^comparison:\d+:(?:old|new):/;
export const sideKey = (version, name, key) => `comparison:${version}:${name}:${key}`;
export const isSide = key => side.test(key ?? '');
export const resourceOf = key => {
  const text = key.replace(side, '');
  return isAbsolute(text) ? URI.file(text) : URI.parse(text, true);
};
/** The text of a cell in a notebook. */
export const isCell = key => !!key?.startsWith('vscode-notebook-cell:');
/** The window names a file of another computer, or one of an extension, by its address. So it does with cells. */
export const fileUri = path => isAddress(path) || isCell(path) ? URI.parse(path, true) : URI.file(path);
export const keyOf = uri => uri.scheme === 'file' ? uri.fsPath : uri.toString();
/** The same, if it is a file at all. */
export function fileKey(uri) {
  const key = keyOf(uri);
  return uri.scheme === 'file' || isAddress(key) ? key : undefined;
}
export const isUntitled = key => !!key?.startsWith('untitled:');
export const isFile = key => !!key && isAbsolute(key);
/** A file of this computer, of the other one, or in the folder of an extension. */
export const isAnyFile = key => isFile(key) || isAddress(key);
/** Where a program can stop. */
export const isSource = key => isAnyFile(key) || isCell(key);

/** How well a language filter fits a text. A cell also fits by its notebook. */
export const rank = (selector, doc) => score(selector, doc.uri ?? resourceOf(doc.path), doc.languageId, true,
  doc.notebook?.uri, doc.notebook?.type);

// Finds every open text by its key, whoever owns it. `files` has the texts
// that belong to the editor, `virtual` those that extensions supply, and
// `compared` finds the sides of comparisons.
export function createTexts(files, virtual, compared) {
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

  const get = key => files.get(key) ?? compared?.(key) ?? view(virtual.get(key));
  const shown = () => virtual.shown().map(view).filter(Boolean);
  return {
    get, has: key => !!get(key),
    at: uri => uri?.scheme && get(keyOf(URI.revive(uri))),
    values: () => [...files.values(), ...shown()],
    versions: () => new Map([...files.values(), ...shown()].map(doc => [doc.path, doc.version])),
  };
}
