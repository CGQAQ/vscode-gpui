// Formatting of cells and notebooks, and all that happens to the text of a
// notebook before it is saved.
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { SaveReason } from 'vs/workbench/common/editor.js';
import { cellKey } from './cell-texts.mjs';
import { documentSettings } from './settings.mjs';
import { isCellText, plain } from './notebook-texts.mjs';
import { keyOf, resourceOf } from './texts.mjs';

const none = CancellationToken.None;
/** Actions of this kind belong to the notebook. The first cell has them. */
const notebookKind = 'notebook';
const formatKind = notebookKind + '.format';
/** The editor only tells of cells with another indentation. */
const usual = { tabSize: 4, insertSpaces: true };
/** How long formatters and code actions can hold back a save. */
const longest = 8000;

// Nobody asked for these changes by hand, so a failure is only noted.
const note = error => { console.warn(error); };

export function createNotebookFormatting({ features, configuration, activate, send, texts }) {
  const { docs, formatting, applyEdits, saveActions, runActions } = features;
  const setting = (book, key) => documentSettings(configuration, { path: book.path }).getValue(key);

  /** A cell as a document, also of a notebook without an editor. */
  function about(book, cell) {
    const path = cellKey(book, cell);
    const doc = docs.get(path) ?? { path, languageId: cell.language, text: plain(cell.source), version: cell.version,
      notebook: { uri: book.uri, type: book.viewType } };
    return { ...doc, indentation: doc.indentation ?? usual };
  }

  const activateFor = cells => Promise.all(['onLanguage', ...new Set(cells.map(cell => 'onLanguage:' + cell.language))].map(activate));

  // An extension can format a whole notebook with a code action.
  async function formatWithAction(book, token) {
    const extension = setting(book, 'notebook.defaultFormatter')?.toLowerCase?.();
    return act(book, book.cells[0], { kinds: [formatKind], excluded: [] }, change, token, { extension, once: true });
  }

  // Texts of cells that change together are one step to undo.
  const change = edits => edits.every(isCellText) ? texts.apply(edits) : applyEdits(edits);

  async function act(book, cell, kinds, apply, token, options) {
    if (!cell || !kinds.kinds.length) return false;
    function current() {
      if (token.isCancellationRequested || book.closed || !book.cells.includes(cell)) throw new Error('The notebook changed meanwhile.');
      return about(book, cell);
    }
    try { return await runActions({ token, apply, current }, kinds, options); } catch (error) {
      note(error);
      return false;
    }
  }

  /** Format cells as one step to undo. Only `explicit` formatting can ask which
   * formatter to use. Returns whether there is one. */
  async function formatCells(book, cells, token, explicit) {
    const languages = new Map(), work = [];
    for (const cell of cells) {
      const doc = about(book, cell);
      if (!languages.has(doc.languageId)) languages.set(doc.languageId, await formatting.choose(doc, explicit));
      const handle = languages.get(doc.languageId)?.handle;
      if (handle !== undefined) work.push({ doc, handle });
    }
    const found = [...languages.values()].filter(Boolean);
    for (const { problem } of found) if (problem) send({ type: 'message', level: 'info', text: problem });
    const edits = await Promise.all(work.map(async ({ doc, handle }) => {
      const changes = await formatting.whole(handle, doc, token).catch(note);
      return (changes ?? []).map(textEdit => ({ resource: resourceOf(doc.path), versionId: doc.version, textEdit }));
    }));
    if (token.isCancellationRequested) return true;
    if (!await texts.apply(edits.flat())) throw new Error('The notebook changed before formatting completed.');
    return found.length > 0;
  }

  // Edits of an action for one cell must not reach into other cells.
  function actOnCell(book, cell, kinds, token) {
    const path = cellKey(book, cell);
    return act(book, cell, kinds, edits => {
      if (edits.every(edit => edit.textEdit && keyOf(URI.revive(edit.resource)) === path)) return texts.apply(edits);
      note(new Error('A code action for one cell cannot change others.'));
      return true;
    }, token);
  }

  async function runSaveActions(book, token) {
    const { kinds, excluded } = saveActions(setting(book, 'notebook.codeActionsOnSave'), true);
    const isWhole = kind => kind === notebookKind || kind.startsWith(notebookKind + '.');
    if (!kinds.length) return;
    await activateFor(book.cells);
    await act(book, book.cells[0], { kinds: kinds.filter(isWhole), excluded }, change, token);
    const others = kinds.filter(kind => !isWhole(kind));
    if (others.length) for (const cell of [...book.cells]) await actOnCell(book, cell, { kinds: others, excluded }, token);
  }

  async function formatOnSave(book, token) {
    if (setting(book, 'notebook.formatOnSave.enabled') !== true) return;
    await activateFor(book.cells);
    if (!await formatWithAction(book, token)) await formatCells(book, book.cells, token, false);
  }

  return {
    about,
    /** Format all of the notebook. */
    async format(book) {
      await activateFor(book.cells);
      if (await formatWithAction(book, none)) return;
      if (!await formatCells(book, book.cells, none, true)) {
        const languages = [...new Set(book.cells.map(cell => cell.language))].join(', ');
        send({ type: 'message', level: 'info', text: `There is no formatter for ${languages || 'this notebook'}.` });
      }
    },
    async beforeRun(book, cells) {
      if (setting(book, 'notebook.formatOnCellExecution') !== true) return;
      await activateFor(cells);
      await formatCells(book, cells, none, false).catch(note);
    },
    /** A step that fails does not keep the notebook from being saved. */
    async beforeSave(book, reason = SaveReason.EXPLICIT) {
      const source = new CancellationTokenSource();
      const timer = setTimeout(() => source.cancel(), longest);
      const isOn = key => setting(book, key) === true, typing = reason === SaveReason.AUTO;
      const steps = [
        () => isOn('files.trimTrailingWhitespace') && texts.tidy(book, 'whitespace', typing),
        () => reason === SaveReason.EXPLICIT && runSaveActions(book, source.token),
        () => !typing && formatOnSave(book, source.token),
        () => (isOn('notebook.insertFinalNewline') || isOn('files.trimFinalNewlines')) && texts.tidy(book, 'ending', typing),
      ];
      const late = new Promise(resolve => source.token.onCancellationRequested(resolve));
      try {
        for (const step of steps) {
          if (!source.token.isCancellationRequested) await Promise.race([Promise.resolve(step()).catch(note), late]);
        }
        if (source.token.isCancellationRequested) {
          send({ type: 'message', level: 'warning', text: 'Formatters or code actions took too long. The notebook was saved without them.' });
        }
      } finally {
        clearTimeout(timer);
        source.dispose();
      }
    },
  };
}
