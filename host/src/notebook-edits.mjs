// WorkspaceEdit ranges refer to the original notebook. Keep all provider
// bytes in memory here, sending only splices and previews to the workbench.
import { isDeepStrictEqual } from 'node:util';
import { LcsDiff } from 'vs/base/common/diff/diff.js';
import { CellEditType as Edit, CellKind, NotebookCellsChangeType as Change } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { SerializableObjectWithBuffers as Envelope } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';
import { changeOf, touch } from './notebook-metadata.mjs';
import { cellsAbove } from './repl.mjs';
import { asOneStep, sendPart } from './whole-edits.mjs';
import { say } from './words.mjs';

function requireValid(condition) {
  if (!condition) throw new Error('Invalid notebook edit');
}
const object = value => !!value && typeof value === 'object' && !Array.isArray(value);
// Cells may run meanwhile.
const editable = book => !book.closed && !book.saving && !book.pendingEdit;

// Extensions note ids and counts beside the cells, also while cells run and
// while someone types. The workbench shows none of it.
const isNote = ({ cellEdit, metadata }) => !metadata?.needsConfirmation
  && (cellEdit?.editType === Edit.Metadata || cellEdit?.editType === Edit.DocumentMetadata);

function prepare(book, edits, { clean, toModel, describe, renderers, budget, notes, still, cancel, surface, status }) {
  const metadata = new Map();
  const ranges = [];
  let documentMetadata;
  for (const { cellEdit: edit, notebookVersionId } of edits) {
    requireValid(notebookVersionId == null || notebookVersionId === book.versionId);
    const { index, count, cells, editType } = edit;
    if (editType === Edit.DocumentMetadata) {
      requireValid(object(edit.metadata));
      documentMetadata = edit.metadata;
      continue;
    }
    requireValid(Number.isSafeInteger(index) && index >= 0 && index <= book.cells.length);
    if (editType === Edit.Metadata) {
      requireValid(index < book.cells.length && object(edit.metadata));
      metadata.set(index, edit.metadata);
    } else {
      // The box of a REPL stays, and stays the last cell.
      requireValid(editType === Edit.Replace && Array.isArray(cells) && Number.isSafeInteger(count)
        && count >= 0 && index + count <= cellsAbove(book).length);
      ranges.push({ index, count, cells });
    }
  }
  // Stable ordering preserves multiple insertions at the same boundary.
  ranges.sort((a, b) => a.index - b.index || a.count - b.count);
  let end = 0, next = book.nextHandle;
  const staged = { ...book, renderers: new Map(book.renderers) };
  for (const range of ranges) {
    requireValid(range.index >= end);
    end = range.index + range.count;
    for (let i = range.index; i < end; i++) {
      requireValid(!metadata.has(i));
      renderers.clear(staged, book.cells[i].handle);
    }
    range.cells = range.cells.map(cell => {
      requireValid((cell.cellKind === CellKind.Code || cell.cellKind === CellKind.Markup)
        && typeof cell.language === 'string' && cell.language.length > 0
        && typeof cell.source === 'string' && cell.source.isWellFormed() && !cell.source.includes('\0')
        && (cell.metadata === undefined || object(cell.metadata)) && Array.isArray(cell.outputs));
      return { ...cell, handle: next++, version: 1 };
    });
  }
  const { change, dirty: noted, own } = changeOf(book, { document: documentMetadata, cells: [...metadata].map(([index, value]) => [book.cells[index], value]) }, clean);
  // New cells are a step in any case, and what comes with them belongs to it.
  const isStep = own || ranges.length > 0 && change.cells.length > 0;
  const events = [];
  if (documentMetadata) events.push({ kind: Change.ChangeDocumentMetadata, metadata: documentMetadata });
  for (const [index, value] of metadata) events.push({ kind: Change.ChangeCellMetadata, index, metadata: value });
  if (ranges.length) events.push({ kind: Change.ModelChange, changes: ranges.map(({ index, count, cells }) =>
    [index, count, cells.map(cell => toModel(book, cell))]) });
  const splices = ranges.map(({ index, count, cells }) => ({
    index, count, cells: cells.map(cell => describe(staged, cell, budget)),
  }));
  const version = book.versionId;
  const dirty = noted || ranges.length > 0;
  const wire = { id: book.id, revision: book.revision, before: cellsAbove(book).map(cell => cell.handle), dirty, splices, still };
  return {
    book, wire, change: isStep ? change : undefined,
    current: () => editable(book) && book.versionId === version && book.revision === wire.revision,
    commit(documents) {
      cancel(book, ranges.flatMap(({ index, count }) => book.cells.slice(index, index + count)));
      const changed = [...metadata.keys()].map(index => book.cells[index]);
      for (const [index, value] of metadata) book.cells[index].metadata = value;
      if (documentMetadata) book.metadata = documentMetadata;
      for (const { index, count, cells } of ranges.reverse()) {
        for (const removed of book.cells.splice(index, count, ...cells)) {
          renderers.clear(book, removed.handle);
          book.retired.set(removed.handle, removed);
        }
      }
      for (const [token, slot] of staged.renderers) {
        if (slot.handle >= book.nextHandle) book.renderers.set(token, slot);
      }
      book.nextHandle = next;
      if (ranges.length) book.cellRevision++;
      if (!notes) book.revision++;
      book.dirty ||= dirty;
      if (ranges.length || isStep) touch(book, ranges.flatMap(({ cells }) => cells.map(cell => cell.handle)));
      for (const cell of changed) status.update(book, cell);
      surface(book);
      return documents.$acceptModelChanged(book.uri,
        new Envelope({ rawEvents: events, versionId: ++book.versionId }), book.dirty, documentMetadata);
    },
  };
}

/** What turns the cells of a notebook into other ones. Cells with the same text
 * stay, and may need other metadata or `outputs`. */
export function editsTo(book, { cells, metadata }, clean) {
  const { transientOutputs, transientCellMetadata, transientDocumentMetadata } = book.serializer.options;
  const about = ({ cellKind, language, source }) => JSON.stringify([cellKind, language, source.replace(/\r\n|\r/g, '\n')]);
  const notes = ({ metadata }) => clean(metadata, transientCellMetadata);
  const printed = ({ outputs, internalMetadata }) => JSON.stringify([internalMetadata?.executionOrder ?? null,
    outputs.map(({ metadata = {}, items }) => [metadata, items.map(({ mime, valueBytes }) =>
      [mime, Buffer.from(valueBytes.buffer).toString('base64')])])]);
  if (book.repl) cells = cells.slice(0, -1);
  const own = cellsAbove(book), edits = [], outputs = [];
  const texts = cells => ({ getElements: () => cells.map(about) });
  const { changes } = new LcsDiff(texts(own), texts(cells)).ComputeDiff(false);
  let shift = 0, at = 0;
  const stay = end => {
    for (; at < end; at++) {
      const cell = own[at], next = cells[at + shift];
      if (!isDeepStrictEqual(notes(cell), notes(next))) edits.push({ editType: Edit.Metadata, index: at, metadata: { ...next.metadata } });
      if (!transientOutputs && !cell.running && printed(cell) !== printed(next)) outputs.push([cell, next]);
    }
  };
  for (const { originalStart, originalLength, modifiedStart, modifiedLength } of changes) {
    stay(originalStart);
    edits.push({ editType: Edit.Replace, index: originalStart, count: originalLength,
      cells: cells.slice(modifiedStart, modifiedStart + modifiedLength) });
    at = originalStart + originalLength;
    shift = modifiedStart + modifiedLength - at;
  }
  stay(own.length);
  if (!isDeepStrictEqual(clean(book.metadata, transientDocumentMetadata), clean(metadata, transientDocumentMetadata))) {
    edits.push({ editType: Edit.DocumentMetadata, metadata: { ...metadata } });
  }
  return { edits, outputs };
}

export function notebookEdits(context) {
  const { byUri, request, documents, selection, single, acceptSelections, send, metadataSteps } = context;
  // With `still`, the list of cells stays where the user looks.
  return async (edits, still = false) => {
    let plans;
    try {
      requireValid(edits.length > 0 && edits.length <= 2048);
      const notes = edits.every(isNote);
      const grouped = new Map();
      let inserted = 0, size = 0;
      for (const edit of edits) {
        requireValid(edit.cellEdit && !edit.textEdit && !edit.newResource && !edit.oldResource);
        const book = byUri(edit.resource);
        requireValid(book && !book.closed && (notes || editable(book)));
        inserted += edit.cellEdit.cells?.length ?? 0;
        const json = JSON.stringify(edit.cellEdit, (key, value) => {
          if (key === 'valueBytes' && value?.buffer instanceof Uint8Array) { size += value.byteLength; return null; }
          return value;
        });
        size += Buffer.byteLength(json);
        requireValid(inserted <= 2048 && size <= 16 * 1024 * 1024);
        if (!grouped.has(book)) grouped.set(book, []);
        grouped.get(book).push(edit);
      }
      const shared = { ...context, notes, still, budget: { bytes: context.richBudget } };
      plans = [...grouped].map(([book, group]) => prepare(book, group, shared));
      if (notes) {
        const tell = () => {
          for (const { book, wire, change } of plans) {
            if (!wire.dirty || !book.attached) continue;
            const step = change && metadataSteps.step(book, change);
            sendPart(send, { type: 'notebook', event: { id: book.id, op: 'metadata', step } });
          }
        };
        await Promise.all(plans.map(plan => plan.commit(documents)));
        if (plans.length > 1) await asOneStep(tell, send); else tell();
        return true;
      }
      if (edits.some(e => e.metadata?.needsConfirmation)) {
        const label = 'Apply notebook edits to ' + plans.map(p => p.book.path ?? p.book.uri.path).join(', ');
        const result = await request({ type: 'pick', title: 'Confirm Workspace Edit', placeholder: label,
          items: [{ handle: 0, label: say('Cancel') }, { handle: 1, label }] });
        if (!result.ok || result.value !== 1) return false;
      }
    } catch { return false; }
    if (!plans.every(plan => plan.current())) return false;
    const { promise, resolve } = Promise.withResolvers();
    for (const { book, wire, change } of plans) {
      book.pendingEdit = promise;
      if (change) wire.metadata = metadataSteps.step(book, change);
    }
    try {
      const visible = plans.filter(({ book }) => book.attached);
      const result = visible.length ? await request({ type: 'notebookEdits', edits: visible.map(plan => plan.wire) })
        : { ok: true };
      if (!result.ok || plans.some(({ book, wire }) => book.closed || book.revision !== wire.revision)) return false;
      await Promise.all(plans.map(plan => plan.commit(documents)));
      for (const { book } of plans) context.status.sync(book, true);
      await Promise.all(plans.map(({ book, wire }, i) => {
        if (!wire.splices.length) return;
        const ranges = result.value?.[visible.indexOf(plans[i])];
        return acceptSelections(book, Array.isArray(ranges) ? selection(book, ranges) : single(book, ranges ?? 0));
      }));
      return true;
    } finally {
      for (const { book } of plans) book.pendingEdit = undefined;
      resolve();
    }
  };
}
