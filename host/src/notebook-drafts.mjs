// What is not saved in notebooks, in files that the workbench keeps beside its
// session. The first line tells which notebook a file is about. The rest is
// what the serializer would write into the notebook.
import { createHash } from 'node:crypto';
import { promises as fs } from 'node:fs';
import { dirname } from 'node:path';

const VERSION = 1;
const digests = new WeakMap();
/** A short name for what a file contains. */
export function digest(bytes) {
  let known = digests.get(bytes);
  if (!known) digests.set(bytes, known = createHash('sha256').update(bytes).digest('hex'));
  return known;
}

export const encode = (about, bytes) =>
  Buffer.concat([Buffer.from(JSON.stringify({ version: VERSION, ...about }) + '\n'), bytes]);

export function decode(file) {
  const end = file.indexOf('\n');
  const { version, ...about } = JSON.parse(file.toString('utf8', 0, Math.max(end, 0)));
  if (version !== VERSION) throw new Error('These changes were kept by another version');
  // A copy, as extensions look at all of the memory below their bytes.
  return { ...about, bytes: Uint8Array.prototype.slice.call(file, end + 1) };
}

export function createDrafts({ serialize, sizeLimit, notify, placeOf }) {
  // The files of the last session, by the address of their notebook.
  const waiting = new Map();

  return {
    found(files) { for (const { uri, file } of files) waiting.set(uri, file); },
    /** The address of a notebook without a path, whose page has the name of the file. */
    addressAt: file => [...waiting].find(([uri, path]) => path === file && !uri.startsWith('file:'))?.[0],
    has: uri => waiting.has(uri.toString()),
    async read(uri) {
      const file = waiting.get(uri.toString());
      return file && { file, ...decode(await fs.readFile(file)) };
    },
    taken: uri => waiting.delete(uri.toString()),
    /** The workbench counts the changes that it knows of, to tell whether these are the last ones. */
    async write(book, { file, count }) {
      try {
        while (book.pendingEdit) await book.pendingEdit;
        if (book.closed) return;
        const limit = sizeLimit() * 1024;
        const size = book.cells.flatMap(({ outputs }) => outputs).flatMap(({ items }) => items)
          .reduce((sum, { valueBytes }) => sum + valueBytes.byteLength, 0);
        if (limit > 0 && size > limit) throw new Error('Notebook too large to backup');
        const { uri, viewType, saved, base = saved && digest(saved) } = book;
        const bytes = await serialize(book);
        await fs.mkdir(dirname(file), { recursive: true });
        await fs.writeFile(file, encode({ uri: uri.toString(), path: placeOf(book), viewType, base }, bytes), { mode: 0o600, flush: true });
        if (book.closed) await fs.rm(file, { force: true });
        else notify(book, 'drafted', { file, count });
      } catch (error) {
        if (!book.closed) notify(book, 'drafted', { file, count, error: error.message });
      }
    },
  };
}
