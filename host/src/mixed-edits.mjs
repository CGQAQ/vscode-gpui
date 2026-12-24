// Cells, texts and files that one edit changes. As in VS Code, one part comes
// after the other, and all of them are one step for Undo.
import { asOneStep } from './whole-edits.mjs';

const isCells = edit => !!edit.cellEdit;
const isCellText = edit => !!edit.textEdit && ['vscode-notebook-cell', 'vscode-interactive-input'].includes(edit.resource?.scheme);
const isFile = edit => !!(edit.oldResource || edit.newResource);

/** Whether the parts of an edit can't change at once. */
export const isMixed = edits => edits.some(isCells) && !edits.every(isCells) || edits.some(isCellText) && edits.some(isFile);

/** Neighbors of the same sort. The texts and names of files belong together. */
export function partsOf(edits) {
  const parts = [], sort = edit => isCells(edit) ? 'cells' : isCellText(edit) ? 'text' : 'file';
  for (const edit of edits) {
    const last = parts.at(-1);
    if (last && sort(last[0]) === sort(edit)) last.push(edit);
    else parts.push([edit]);
  }
  return parts;
}

export function createMixedEdits({ questions, confirm, trusted, applyCells, applyOthers, send }) {
  // Listeners can make such an edit while another one goes on.
  let open = 0;
  return async edits => {
    if (!await trusted()) return false;
    // Nothing has changed yet when the user says no.
    const labels = await questions(edits);
    if (labels.length && !await confirm(labels)) return false;
    if (!open++) send({ type: 'editGroup', open: true });
    try {
      return await asOneStep(async () => {
        for (const part of partsOf(edits.map(({ metadata, ...edit }) => edit))) {
          if (!await (isCells(part[0]) ? applyCells(part) : applyOthers(part))) return false;
        }
        return true;
      });
    } finally { if (!--open) send({ type: 'editGroup', open: false }); }
  };
}
