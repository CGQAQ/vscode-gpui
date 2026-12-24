// Which kernel a notebook had, for the next time that it opens, and the
// kernels that were used last. Both belong to the workspace, as in VS Code.
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { replaceState } from './profile-files.mjs';

const mostBooks = 1000;
const mostRecent = 5;

const texts = value => Object.entries(value ?? {}).filter(([, id]) => typeof id === 'string');

export function createKernelMemory(file, report) {
  // The notebook that was used last comes last.
  const books = new Map();
  const recent = new Map();
  try {
    const old = file && existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
    for (const [book, id] of texts(old.books)) books.set(book, id);
    for (const [type, ids] of Object.entries(old.recent ?? {})) {
      if (Array.isArray(ids)) recent.set(type, ids.filter(id => typeof id === 'string').slice(0, mostRecent));
    }
  } catch { /* Start again without a file that nobody can read. */ }

  const key = book => book.viewType + ' ' + book.uri.toString();
  function save() {
    if (!file) return;
    try {
      mkdirSync(dirname(file), { recursive: true, mode: 0o700 });
      replaceState(file, { books: Object.fromEntries(books), recent: Object.fromEntries(recent) });
    } catch (error) { report(error); }
  }

  return {
    of: book => books.get(key(book)),
    recent: type => recent.get(type) ?? [],
    use(book, id) {
      const last = recent.get(book.viewType) ?? [];
      if (books.get(key(book)) === id && last[0] === id) return;
      books.delete(key(book));
      books.set(key(book), id);
      for (const old of books.keys()) {
        if (books.size <= mostBooks) break;
        books.delete(old);
      }
      recent.set(book.viewType, [id, ...last.filter(other => other !== id)].slice(0, mostRecent));
      save();
    },
    forget(book) { if (books.delete(key(book))) save(); },
    /** Forget the order of the list. Notebooks keep their kernels. */
    clear() {
      recent.clear();
      save();
    },
  };
}
