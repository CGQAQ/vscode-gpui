// Two versions of a notebook side by side. Its serializer reads both, and the
// workbench gets the cells in pairs. A version that is open as a notebook is
// compared as it is there, with all edits.
import { createHash } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import { Worker } from 'node:worker_threads';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { toFormattedString } from 'vs/base/common/jsonFormatter.js';
import { URI } from 'vs/base/common/uri.js';
import { CellEditType as Edit, CellKind, CellUri } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { clip } from './notebook-outputs.mjs';
import { isThere } from './remote/authorities.mjs';

const pause = 200;
/** After this time the cells are matched by equality alone. */
const patience = 5000;
const maxDetails = 256 * 1024;
const allDetails = 8 * 1024 * 1024;
const isFile = uri => uri?.scheme === 'file' || isThere(uri);

const bytes = item => Buffer.from(item.valueBytes.buffer);
const equal = (a, b) => isDeepStrictEqual(a ?? {}, b ?? {});
const isPicture = mime => mime.startsWith('image/') && !mime.endsWith('+xml');
const decode = item => bytes(item).toString(isPicture(item.mime) ? 'base64' : 'utf8');
const copies = outputs => outputs.map(output => ({ ...output }));
/** Other metadata, except for what files do not keep. */
const restored = (now, before, transient) => ({
  ...Object.fromEntries(Object.entries(now ?? {}).filter(([key]) => transient?.[key])), ...before });

/** The metadata of a cell or a notebook as text. The language of a cell is a
 * part of it, so that it can come back with the rest. */
function metadataText(metadata, language) {
  return toFormattedString({ ...(language && { language }), ...metadata, ...(language && { language }) }, {});
}

/** The outputs of a cell as text: what it printed, or all there is as JSON. */
function outputsText(outputs) {
  const { items } = outputs.length === 1 ? outputs[0] : { items: [] };
  if (items.length && items.every(({ mime }) => mime === items[0].mime)) return items.map(decode).join('');
  return JSON.stringify(outputs.map(({ metadata, items }) => ({ metadata,
    outputItems: items.map(item => ({ mimeType: item.mime, data: decode(item) })) })), undefined, '\t');
}

function compareOutputs(before, after) {
  if (before.length !== after.length) return 'other';
  let found = 'same';
  for (const [i, a] of before.entries()) {
    const b = after[i];
    if (a.items.length !== b.items.length
      || a.items.some((item, j) => item.mime !== b.items[j].mime || !bytes(item).equals(bytes(b.items[j])))) return 'other';
    if (!equal(a.metadata, b.metadata)) found = 'metadata';
  }
  return found;
}

function work(workerData, time) {
  const { promise, resolve, reject } = Promise.withResolvers();
  const worker = new Worker(NOTEBOOK_COMPARE_WORKER, { eval: true, workerData });
  const timer = setTimeout(resolve, time);
  worker.once('message', resolve);
  worker.once('error', reject);
  return promise.finally(() => {
    clearTimeout(timer);
    return worker.terminate();
  });
}

/** Cells that are the same or changed, and cells that only one side has. */
async function matchCells(sides, { transientOutputs }) {
  // Only equality counts for what an output holds, and pictures can be large.
  const digest = item => ({ buffer: createHash('sha256').update(bytes(item)).digest() });
  const cells = sides.map((cells, side) => cells.map(({ source, language, cellKind, outputs, metadata, internalMetadata }, handle) => ({
    handle, url: CellUri.generate(URI.from({ scheme: 'compared', path: '/' + side }), handle).toString(),
    source: source.split(/\r\n|\r|\n/), eol: '\n', versionId: 1, language, cellKind, metadata,
    internalMetadata: { internalId: internalMetadata?.internalId },
    outputs: transientOutputs ? [] : outputs.map(({ metadata = {}, items }) => ({ metadata,
      outputs: items.map(item => ({ mime: item.mime, data: digest(item) })) })),
  })));
  return await work({ sides: cells }, patience) ?? await work({ sides: cells, quick: true }, 2 * patience)
    ?? Promise.reject(new Error('Comparing the cells takes too long.'));
}

export function createComparisons({ api, serializerFor, typesOf, byUri, read, document, show, outputs, applyEdits, changeMetadata, clean, send }) {
  const compared = new Map();

  async function side(entry, index) {
    const uri = URI.parse(entry.addresses[index], true);
    const { handle, options } = entry.serializer;
    const book = byUri(uri);
    let { cells, metadata } = book ?? {};
    if (!book) {
      // Edits in a notebook that was closed without saving are gone.
      if (entry.round > 1 && isFile(uri)) entry.texts[index] = await read(uri).catch(() => entry.texts[index]);
      const data = entry.texts[index];
      ({ cells, metadata } = data.length ? (await api.$dataToNotebook(handle, VSBuffer.wrap(Buffer.from(data)), CancellationToken.None)).value
        : { cells: [] });
    }
    // The cells of an open notebook change while others are read.
    return { metadata: clean(metadata, options.transientDocumentMetadata), cells: cells.map(cell => ({ ...cell, outputs: copies(cell.outputs),
      metadata: clean(cell.metadata, options.transientCellMetadata), handle: book && cell.handle })) };
  }

  async function compute(entry) {
    const { transientOutputs } = entry.serializer.options;
    const sides = await Promise.all([side(entry, 0), side(entry, 1)]);
    const cells = sides.map(({ cells }) => cells);
    const items = await matchCells(cells, entry.serializer.options);
    // Without a place for pages, a custom renderer gives way to the next one.
    const look = { viewType: entry.viewType, renderers: { size: Infinity }, picks: new Map() };
    const budget = { bytes: 32 * 1024 * 1024 };
    let room = allDetails;
    const describe = (side, index) => {
      const cell = cells[side][index];
      const { cellKind, language, source, metadata } = cell;
      const found = { index, language, text: source.replace(/\r\n|\r/g, '\n'), metadata: metadataText(metadata, language) };
      if (cellKind !== CellKind.Code || transientOutputs) return found;
      const details = clip(outputsText(cell.outputs), Math.max(1024, Math.min(room, maxDetails))).text;
      room -= details.length;
      return { ...found, details, ...outputs.preview(look, { ...cell, handle: index }, budget) };
    };
    const answer = items.map(({ type, originalCellIndex, modifiedCellIndex }) => ({ kind: type,
      // Both sides of an unchanged cell are the same.
      ...(originalCellIndex !== undefined && type !== 'unchanged' && { original: describe(0, originalCellIndex) }),
      ...(modifiedCellIndex !== undefined && { modified: describe(1, modifiedCellIndex) }),
      ...(type === 'modified' && !transientOutputs && {
        outputs: compareOutputs(cells[0][originalCellIndex].outputs, cells[1][modifiedCellIndex].outputs) }) }));
    return { state: { items, sides }, answer: { viewType: entry.viewType, items: answer,
      metadata: sides.map(({ metadata }) => metadataText(metadata)) } };
  }

  async function update(entry) {
    const { version } = entry;
    const round = ++entry.round;
    const found = await compute(entry).catch(error => ({ answer: { error: error.message } }));
    if (compared.get(version) !== entry || entry.round !== round) return;
    entry.state = found.state;
    send({ type: 'notebookCompared', version, round, ...found.answer });
  }

  async function compare({ version, path, original, modified, texts }) {
    const entry = { version, round: 0, addresses: [original, modified], texts };
    compared.set(version, entry);
    try {
      [entry.viewType] = typesOf(path);
      if (!entry.viewType) throw new Error('No extension can read this notebook.');
      entry.serializer = await serializerFor(entry.viewType);
    } catch (error) {
      return send({ type: 'notebookCompared', version, round: 0, error: error.message });
    }
    await update(entry);
  }

  /** Compare again after a notebook changed or was closed. */
  function touched(book) {
    for (const entry of compared.values()) {
      const shows = entry.addresses.some(address => URI.parse(address, true).toString() === book.uri.toString());
      if (!shows || !entry.serializer || entry.timer) continue;
      entry.timer = setTimeout(() => {
        entry.timer = undefined;
        void update(entry);
      }, pause);
    }
  }

  function forget({ version }) {
    clearTimeout(compared.get(version)?.timer);
    compared.delete(version);
  }

  /** A cell that takes the place of the one that changed. So one step back
   * brings all of that one again. */
  function replaced({ items, sides }, book, item, part) {
    const { type, originalCellIndex, modifiedCellIndex } = items[item] ?? {};
    if (type !== 'modified') return;
    const [before, seen] = [sides[0].cells[originalCellIndex], sides[1].cells[modifiedCellIndex]];
    const index = seen.handle === undefined ? modifiedCellIndex : book.cells.findIndex(cell => cell.handle === seen.handle);
    const cell = book.cells[index];
    const { transientCellMetadata } = book.serializer.options;
    if (!cell || cell.source !== seen.source || cell.language !== seen.language
      || !equal(clean(cell.metadata, transientCellMetadata), seen.metadata) || compareOutputs(cell.outputs, seen.outputs) !== 'same') return;
    const { cellKind, internalMetadata, mime } = cell;
    const next = { cellKind, internalMetadata, mime, language: cell.language, source: cell.source,
      metadata: cell.metadata, outputs: cell.outputs };
    if (part === 'input') next.source = before.source;
    if (part === 'outputs') next.outputs = copies(before.outputs);
    if (part === 'metadata') Object.assign(next, { language: before.language,
      metadata: restored(cell.metadata, before.metadata, transientCellMetadata) });
    return { editType: Edit.Replace, index, count: 1, cells: [next] };
  }

  /** Bring a part of the original back into the notebook, without saving it. */
  async function revert({ version, round, item, part }) {
    const entry = compared.get(version);
    const uri = entry && URI.parse(entry.addresses[1], true);
    if (!isFile(uri)) return;
    const book = await document(uri);
    const { state } = entry;
    const whole = part === 'notebook';
    const edit = entry.round === round && state && (whole || replaced(state, book, item, part));
    if (!edit) {
      touched(book);
      throw new Error('The notebook changed since it was compared.');
    }
    if (!book.attached) await show(uri, undefined, { background: true });
    if (whole) {
      const { transientDocumentMetadata } = book.serializer.options;
      return changeMetadata(book, restored(book.metadata, state.sides[0].metadata, transientDocumentMetadata));
    }
    if (!await applyEdits([{ resource: book.uri, cellEdit: edit }])) throw new Error('Could not change the notebook. Try again when no cell runs.');
  }

  return { compare, forget, revert, touched };
}
