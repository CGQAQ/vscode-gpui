import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { relative } from 'node:path';
import { relativePath } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { codicon } from './extensions.mjs';
import { isAnyFile, keyOf } from './texts.mjs';
import { say } from './words.mjs';
import { containingFolder } from './workspace.mjs';

const plain = text => text?.replace(/\r\n?/g, '\n');

/** Whether an edit of an extension asks to be seen before it is made. */
export const wantsReview = edits => edits.some(e => e.metadata?.needsConfirmation);

/** Lets the user choose between the changes of a refactoring before they are made. */
export function createRefactorPreview({ docs, virtual, folders, readText, exists, request, send }) {
  // The file, also one of another computer, unless an extension has this text open.
  const fileOf = uri => {
    const key = keyOf(uri);
    return isAnyFile(key) && !virtual.get(key) ? key : undefined;
  };

  async function read(uri) {
    const file = fileOf(uri);
    if (!file) return plain(virtual.get(uri.toString())?.text);
    const doc = docs.get(file);
    return plain(doc ? doc.text : await readText(file).catch(() => undefined));
  }

  // A soft operation that finds its file in the wanted state does nothing.
  async function idle({ oldResource, newResource, options = {} }) {
    const uri = URI.revive(newResource ?? oldResource);
    if (!fileOf(uri)) return false;
    if (!newResource) return !!options.ignoreIfNotExists && !await exists(uri);
    return options.overwrite === undefined && !!options.ignoreIfExists && await exists(uri);
  }

  function describe(edit, index) {
    const { label, description, iconPath, needsConfirmation } = edit.metadata ?? {};
    const about = { index, label, description, confirm: !!needsConfirmation,
      ...typeof iconPath?.id === 'string' && codicon('$(' + iconPath.id + ')') };
    const place = resource => {
      const uri = URI.revive(resource);
      return { uri: uri.toString(), path: fileOf(uri) };
    };
    if (edit.textEdit) {
      const { range, text, insertAsSnippet } = edit.textEdit;
      return { ...about, kind: 'text', ...place(edit.resource),
        start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
        end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
        text: plain(insertAsSnippet ? SnippetParser.asInsertText(text) : text) };
    }
    const { oldResource, newResource, options } = edit;
    if (oldResource && newResource) return { ...about, kind: 'rename', ...place(oldResource), target: place(newResource) };
    if (oldResource) return { ...about, kind: 'delete', ...place(oldResource) };
    const contents = options?.contents?.value;
    return { ...about, kind: 'create', ...place(newResource),
      text: contents && Buffer.from(contents, 'base64').toString() };
  }

  function name(uri) {
    const folder = fileOf(uri) && containingFolder(folders(), keyOf(uri));
    if (uri.scheme === 'file') return folder ? relative(folder.uri.fsPath, uri.fsPath) : uri.fsPath;
    return folder && relativePath(folder.uri, uri) || uri.path;
  }

  /** The edits that were accepted, or `undefined` if all were discarded. */
  async function review(edits) {
    const shown = [], sources = new Map();
    for (const [index, edit] of edits.entries()) {
      if (!edit.textEdit && (!edit.oldResource && !edit.newResource || await idle(edit))) continue;
      shown.push(describe(edit, index));
      const uri = URI.revive(edit.textEdit ? edit.resource : edit.oldResource ?? edit.newResource);
      if (!sources.has(uri.toString())) sources.set(uri.toString(), { uri, text: await read(uri) });
    }
    const files = [...sources].map(([uri, { text }]) => ({ uri, text }));
    const { ok, value } = await request({ type: 'refactorPreview', files, edits: shown });
    if (!ok || !Array.isArray(value)) return;
    const changed = [];
    for (const { uri, text } of sources.values()) if (await read(uri) !== text) changed.push(name(uri));
    if (changed.length) {
      const text = changed.length === 1
        ? say`Cannot apply refactoring because '${changed[0]}' has changed in the meantime.`
        : say`Cannot apply refactoring because ${changed.length} other files have changed in the meantime.`;
      send({ type: 'message', level: 'warn', text });
      return;
    }
    // What was shown needs no other question. The texts are still the same,
    // so a new version of a document that was opened again does not matter.
    const refused = new Set(shown.map(({ index }) => index));
    for (const index of value) refused.delete(index);
    return edits.filter((_, index) => !refused.has(index))
      .map(edit => ({ ...edit, versionId: undefined, metadata: undefined }));
  }
  return { review };
}
