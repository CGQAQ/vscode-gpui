// Code OSS's BulkTextEditSequence targets exactly one document. Ranges
// within a step are simultaneous, subsequent steps address the new text.
import { URI } from 'vs/base/common/uri.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { keyOf } from './texts.mjs';

export function singleTextResource(edits) {
  const uri = edits[0]?.resource && URI.revive(edits[0].resource);
  if (!uri?.scheme || edits.some(edit => !edit.textEdit || edit.metadata?.needsConfirmation ||
      URI.revive(edit.resource)?.toString() !== uri.toString())) return;
  return uri;
}

/**
 * Edits of a text run in the order in which extensions ask for them. Otherwise
 * a later one could overtake, and the earlier one would no longer fit.
 */
export function createEditOrder() {
  const last = new Map();
  return (edits, run) => {
    // What asks the user or touches files can take any time.
    if (edits.some(edit => !edit.textEdit || edit.metadata?.needsConfirmation)) return run();
    const keys = new Set(edits.map(edit => URI.revive(edit.resource)?.toString()));
    const before = [...keys].map(key => last.get(key)).filter(Boolean);
    const done = before.length ? Promise.all(before).then(run) : run();
    const settled = done.then(() => {}, () => {}).then(() => {
      for (const key of keys) if (last.get(key) === settled) last.delete(key);
    });
    for (const key of keys) last.set(key, settled);
    return done;
  };
}

export function editSequences({ docs, virtual, diffDocuments, settle, fromDisk, editTransaction, request, participant }) {
  return async function applySequence(steps) {
    try {
      const uri = singleTextResource(steps.flatMap(({ edit }) => edit.edits));
      if (!uri || participant()) return false;
      const key = keyOf(uri);
      const local = uri.scheme === 'file' || docs.has(key);
      if (local && (uri.query || uri.fragment || diffDocuments.get(key))) return false;
      const doc = local ? docs.get(key) : virtual.get(key);
      steps = await Promise.all(steps.map(async step => ({ ...step, edit: { ...step.edit, edits: await settle(step.edit.edits) } })));
      if (!local && (!doc?.writable || (!doc.displayed && !doc.draft))) return false;
      if (steps[0].edit.edits.some(e => e.versionId != null && e.versionId !== doc?.version)) return false;
      const disk = doc ? undefined : await fromDisk(key);
      let text = doc?.text ?? disk.text;
      let crlf = doc?.crlf ?? text.includes('\r\n');
      let bytes = 0;
      const changes = [];
      for (const { edit, undoStopBefore = true, undoStopAfter = true } of steps) {
        if (!edit.edits.length) continue;
        // ModelEditTask inserts snippet text without starting a live session.
        const edits = edit.edits.map(({ textEdit }) => textEdit.insertAsSnippet
          ? { ...textEdit, insertAsSnippet: false, text: SnippetParser.asInsertText(textEdit.text) }
          : textEdit);
        const next = editTransaction(text, edits, undefined, uri.path, crlf);
        const newline = next.crlf ?? crlf;
        if (next.text === text && crlf === newline) continue;
        text = next.text;
        crlf = newline;
        bytes += Buffer.byteLength(text);
        if (bytes > 64 * 1024 * 1024) return false;
        changes.push({ text, crlf, spans: doc && next.spans, undoStopBefore, undoStopAfter });
      }
      if (!changes.length) return false;
      if (doc?.draft && !doc.displayed) {
        return await virtual.applyDrafts([{ ...virtual.edit(doc, text, crlf), steps: changes }], async () => true);
      }
      const target = local
        ? { kind: 'file', path: key, version: doc?.version, original: disk?.original, encoding: disk?.encoding }
        : { kind: 'virtual', uri: key, model: doc.model, version: doc.version };
      return (await request({ type: 'workspaceEditSequence', target, steps: changes })).ok;
    } catch {
      // Invalid ranges, overlapping edits and failed disk reads reject the
      // entire transaction. No native requests have been sent while planning.
      return false;
    }
  };
}
