import { URI } from 'vs/base/common/uri.js';
import { plain, resource } from './diff-documents.mjs';
import { isAnyFile, keyOf } from './texts.mjs';

// Extensions have an editor for each text on the screen, not only for those
// of the tabs: for the original of a comparison, the files in a list, a peek
// and the output.
const prefix = 'more:';

const position = at => Number.isSafeInteger(at?.line) && Number.isSafeInteger(at?.character);
const spans = list => Array.isArray(list) && list.every(({ start, end }) => position(start) && position(end));

/** What the window calls the selections of an editor, as for a document. */
function cursorOf(selections) {
  if (!Array.isArray(selections) || !selections.length || !selections.flat().every(position)) return;
  const [[anchor, activePosition], ...secondary] = selections;
  return { anchor, activePosition, secondary };
}

/**
 * `find` gets a document by its key. `focus` brings the editors of extensions
 * in line with all of this, and `moved` tells them about one of them.
 */
export function createMoreEditors({ find, quiet, compared, focus, moved, modifiedId }) {
  let editors = new Map(), front = null;
  // The version of the comparison with the cursor in a list of files.
  let chosen;
  // The modified texts of comparisons in tabs. Only their selections are here.
  let sides = new Map();
  let texts = new Map();

  function text(id, version, sent) {
    const last = texts.get(id);
    if (sent?.version === version && typeof sent.text === 'string') {
      // A long text that only grows comes in parts.
      const start = sent.after === undefined ? '' : last?.version === sent.after ? last.text : undefined;
      if (start !== undefined) return { version, text: start + sent.text };
    }
    return last?.version === version ? last : undefined;
  }

  /** A file is read for extensions as if they had opened it. */
  function read({ key }) {
    if (!isAnyFile(key) || find(key)) return;
    // Without the file there is no editor, as before.
    quiet.open(key).then(() => focus(), () => {}).then(() => compared.refresh());
  }

  async function accept({ editors: list, texts: sent = [], active = null, chosen: version }) {
    if (!Array.isArray(list)) return;
    chosen = version ?? undefined;
    const next = new Map(), known = new Map(), changes = [], listed = {};
    sides = new Map();
    for (const { id, tabId, modified, uri: address, side, version, languageId, lineNumbers, selections, ranges, source } of list) {
      const cursor = cursorOf(selections);
      if (typeof id !== 'string' || !id.startsWith(prefix) || !Number.isSafeInteger(version) || !cursor || !spans(ranges)) continue;
      if (modified !== undefined) {
        const own = modifiedId(tabId, modified);
        sides.set(own, { id, version, cursor });
        changes.push({ id: own, cursor, source });
        continue;
      }
      let uri;
      try { uri = resource(address, side); } catch { continue; }
      const body = text(id, version, sent.find(text => text.id === id));
      if (body) known.set(id, body);
      next.set(id, { id, uri, key: keyOf(uri), address, side, version, languageId, lineNumbers, cursor, ranges,
        text: uri.scheme === 'file' ? undefined : body?.text });
      if (side && body) (listed[version] ??= []).push({ side, path: keyOf(uri), version, text: body.text });
      changes.push({ id, cursor, ranges, source });
    }
    editors = next;
    texts = known;
    front = typeof active === 'string' ? active : null;
    const delta = {};
    await compared.share([...editors.values()].filter(({ uri, text }) => uri.scheme !== 'file' && text !== undefined), delta);
    await focus(delta);
    compared.list(listed);
    for (const change of changes) await moved(change);
    for (const editor of editors.values()) read(editor);
  }

  return {
    accept, has: id => editors.has(id), get: id => editors.get(id),
    document: id => editors.has(id) ? find(editors.get(id).key) : undefined,
    /** How long the text is for the window. */
    length: id => plain(find(editors.get(id).key).text).length,
    /** Whether an editor shows this file. */
    shows: path => [...editors.values()].some(({ key }) => key === path),
    ids: () => [...editors.keys()],
    /** The sides of the file with the cursor in a list. One with an editor of a tab is not here. */
    chosen: () => [...editors.values()].filter(({ side, version }) => side && version === chosen).map(({ id }) => id),
    /** The one with the keyboard. */
    front: () => front,
    cursor: id => (editors.get(id) ?? sides.get(id))?.cursor,
    /** How the window calls an editor, and which text it has there. */
    target(id) {
      const editor = editors.get(id) ?? sides.get(id);
      return editor && { id: editor.id, version: editor.version };
    },
    /** A file that was closed is still in the others. */
    reread() { for (const editor of editors.values()) read(editor); },
  };
}
