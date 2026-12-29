// What is in the interactive windows and in REPLs without a file, as files. The
// workbench opens these files like notebooks after a restart. A window that the
// user closes leaves nothing.
import { mkdirSync, promises as fs, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { replaceFile, replaceFileSync } from './replace-file.mjs';

const NAME = /^((?:Interactive|Repl)-[1-9]\d{0,8})\.interactive$/;
// Text that a kernel prints piece by piece is not worth a file each time.
const PAUSE = 500;

const KILOBYTE = 1024;

/** Whether outputs are small enough to be kept. Zero means that all are. */
function fits(cells, limit) {
  if (!(limit > 0)) return true;
  let size = 0;
  for (const { outputs } of cells) for (const { items } of outputs) for (const { valueBytes } of items) size += valueBytes.byteLength;
  return size <= limit * KILOBYTE;
}

/** `limit` counts for all outputs together, in kilobytes. */
export function encode({ name, metadata, cells, input, repl, uri, viewType, dirty }, kernel, limit = 0) {
  const keeps = fits(cells, limit);
  const bytes = data => Buffer.from(data.buffer).toString('base64');
  return JSON.stringify({
    version: 1, name, metadata, kernel, text: input?.source, language: input?.language,
    repl: repl && { label: repl.label, uri: uri.toString(), viewType, dirty },
    cells: cells.map(({ cellKind, language, mime, source, metadata, internalMetadata, outputs }) => ({
      cellKind, language, mime, source, metadata, internalMetadata,
      outputs: (keeps ? outputs : []).map(({ outputId, metadata, items }) => ({
        outputId, metadata, items: items.map(({ mime, valueBytes }) => ({ mime, data: bytes(valueBytes) })),
      })),
    })),
  });
}

export function decode(text) {
  const { version, name, metadata, kernel, text: draft, language, repl, cells } = JSON.parse(text);
  if (version !== 1 || !Array.isArray(cells)) throw new Error('This interactive window was kept by another version');
  const bytes = data => VSBuffer.wrap(Buffer.from(data, 'base64'));
  return {
    name, kernel, language, text: draft, repl,
    data: {
      metadata: metadata ?? {},
      cells: cells.map(({ outputs, ...cell }) => ({
        ...cell, outputs: outputs.map(({ items, ...output }) => ({
          ...output, items: items.map(({ mime, data }) => ({ mime, valueBytes: bytes(data) })),
        })),
      })),
    },
  };
}

export function createBackups({ storage, describe, report }) {
  const folder = join(storage, 'interactive');
  const waiting = new Map();
  const at = name => join(folder, name + '.interactive');
  // Texts of the same moment must not be written in two orders.
  let last = Promise.resolve();

  async function write(book) {
    const path = at(book.kept);
    if (book.closed) return;
    await fs.mkdir(folder, { recursive: true });
    await fs.writeFile(path + '.tmp', describe(book), { mode: 0o600 });
    await replaceFile(path + '.tmp', path);
  }
  const queue = task => last = last.then(task).catch(report);

  return {
    at,
    has: name => fs.access(at(name)).then(() => true, () => false),
    /** The name of the window that a file belongs to. */
    async nameOf(path) {
      const [, name] = NAME.exec(basename(path)) ?? [];
      if (!name) return;
      const same = await Promise.all([dirname(path), folder].map(dir => fs.realpath(dir))).catch(() => []);
      return same.length && same[0] === same[1] ? name : undefined;
    },
    read: async name => decode(await fs.readFile(at(name), 'utf8')),
    write: book => queue(() => write(book)),
    /** Something in the window changed. */
    changed(book) {
      if (waiting.has(book)) return;
      waiting.set(book, setTimeout(() => {
        waiting.delete(book);
        queue(() => write(book));
      }, PAUSE).unref());
    },
    remove(book) {
      clearTimeout(waiting.get(book));
      waiting.delete(book);
      return queue(() => fs.rm(at(book.kept), { force: true }));
    },
    /** The editor quits, and nothing runs after this. */
    shutdown() {
      for (const [book, timer] of waiting) {
        clearTimeout(timer);
        try {
          mkdirSync(folder, { recursive: true });
          writeFileSync(at(book.kept) + '.last', describe(book), { mode: 0o600 });
          replaceFileSync(at(book.kept) + '.last', at(book.kept));
        } catch (error) { report(error); }
      }
      waiting.clear();
    },
  };
}
