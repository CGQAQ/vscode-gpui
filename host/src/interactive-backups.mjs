// What is in the interactive windows, as files. The workbench opens these files
// like notebooks after a restart. A window that the user closes leaves nothing.
import { mkdirSync, promises as fs, renameSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { VSBuffer } from 'vs/base/common/buffer.js';

const NAME = /^Interactive-([1-9]\d{0,8})\.interactive$/;
// Text that a kernel prints piece by piece is not worth a file each time.
const PAUSE = 500;

export function encode({ name, metadata, cells, input }, kernel) {
  const bytes = data => Buffer.from(data.buffer).toString('base64');
  return JSON.stringify({
    version: 1, name, metadata, kernel, text: input.source, language: input.language,
    cells: cells.map(({ cellKind, language, mime, source, metadata, internalMetadata, outputs }) => ({
      cellKind, language, mime, source, metadata, internalMetadata,
      outputs: outputs.map(({ outputId, metadata, items }) => ({
        outputId, metadata, items: items.map(({ mime, valueBytes }) => ({ mime, data: bytes(valueBytes) })),
      })),
    })),
  });
}

export function decode(text) {
  const { version, name, metadata, kernel, text: draft, language, cells } = JSON.parse(text);
  if (version !== 1 || !Array.isArray(cells)) throw new Error('This interactive window was kept by another version');
  const bytes = data => VSBuffer.wrap(Buffer.from(data, 'base64'));
  return {
    name, kernel, language, text: draft,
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
  const at = number => join(folder, `Interactive-${number}.interactive`);
  // Texts of the same moment must not be written in two orders.
  let last = Promise.resolve();

  async function write(book) {
    const path = at(book.number);
    if (book.closed) return;
    await fs.mkdir(folder, { recursive: true });
    await fs.writeFile(path + '.tmp', describe(book), { mode: 0o600 });
    await fs.rename(path + '.tmp', path);
  }
  const queue = task => last = last.then(task).catch(report);

  return {
    at,
    has: number => fs.access(at(number)).then(() => true, () => false),
    /** The number of the window that a file belongs to. */
    async number(path) {
      const [, number] = NAME.exec(basename(path)) ?? [];
      if (!number) return;
      const same = await Promise.all([dirname(path), folder].map(dir => fs.realpath(dir))).catch(() => []);
      return same.length && same[0] === same[1] ? Number(number) : undefined;
    },
    read: async number => decode(await fs.readFile(at(number), 'utf8')),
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
      return queue(() => fs.rm(at(book.number), { force: true }));
    },
    /** The editor quits, and nothing runs after this. */
    shutdown() {
      for (const [book, timer] of waiting) {
        clearTimeout(timer);
        try {
          mkdirSync(folder, { recursive: true });
          writeFileSync(at(book.number) + '.last', describe(book), { mode: 0o600 });
          renameSync(at(book.number) + '.last', at(book.number));
        } catch (error) { report(error); }
      }
      waiting.clear();
    },
  };
}
