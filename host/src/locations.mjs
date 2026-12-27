import { URI } from 'vs/base/common/uri.js';
import { Position } from 'vs/editor/common/core/position.js';
import { Range } from 'vs/editor/common/core/range.js';
import { DEFAULT_WORD_REGEXP, getWordAtText } from 'vs/editor/common/core/wordHelper.js';
import { ReferencesModel } from 'vs/editor/contrib/gotoSymbol/browser/referencesModel.js';
import { keyOf } from './texts.mjs';

const asRange = r => ({
  start: { line: r.startLineNumber - 1, character: r.startColumn - 1 },
  end: { line: r.endLineNumber - 1, character: r.endColumn - 1 },
});

const FIND = 'editor.action.findReferences';
export const GO = 'editor.action.goToLocations';
export const locationCommands = new Set([
  FIND, GO, 'editor.action.peekLocations', 'editor.action.showReferences',
]);

// Sorted by file and position, each place once. `best` is the one that the
// first extension named first. `opens` tells which resources can be shown.
export function sortedPlaces(found, opens) {
  const links = new Map();
  for (const link of found) {
    const uri = URI.revive(link.uri);
    if (!uri || !opens(uri)) continue;
    const key = uri.toString() + Range.lift(link.targetSelectionRange ?? link.range);
    if (!links.has(key)) links.set(key, { ...link, uri });
  }
  const model = new ReferencesModel([...links.values()], '');
  try {
    return {
      links: model.references.map(({ uri, range, link }) => ({
        targetUri: uri.toString(), targetRange: asRange(link.range), targetSelectionRange: asRange(range),
      })),
      best: Math.max(0, model.references.indexOf(model.firstReference())),
    };
  } finally {
    model.dispose();
  }
}

export function wordAt(text, position) {
  const line = text.split(/\r\n?|\n/)[position.lineNumber - 1] ?? '';
  return getWordAtText(position.column, DEFAULT_WORD_REGEXP, line, 0)?.word;
}

// Extensions pass a file, a position in it and the places that belong to it.
// `related` says what they are, if the app itself looked for them.
export async function showLocations(id, [resource, position, places, multiple, noResults, inPeek], request, opens, placeTexts, related) {
  const uri = URI.revive(resource);
  const optional = (value, type) => value === undefined || value === null || typeof value === type;
  if (!uri?.scheme || !Position.isIPosition(position)) throw new Error('Expected a URI and a position.');
  if (id !== FIND && !(Array.isArray(places) && optional(multiple, 'string') && optional(inPeek, 'boolean'))) {
    throw new Error('Expected a list of locations.');
  }
  if (!opens(uri)) throw new Error('Cannot show locations of ' + uri.toString(true));
  const from = { path: keyOf(uri), position: { line: position.lineNumber - 1, character: position.column - 1 } };
  const found = id !== FIND && sortedPlaces(places, opens);
  const { ok } = await request(id === FIND ? { type: 'findReferences', ...from } : {
    type: 'showLocations', ...from, ...found, texts: await placeTexts?.(found.links), multiple,
    noResults: id === GO && noResults ? String(noResults) : undefined, peek: id !== GO || inPeek === true, related,
  });
  if (!ok) throw new Error('Cannot open ' + keyOf(uri));
}
