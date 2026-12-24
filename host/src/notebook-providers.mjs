// Notebooks that an extension keeps in a file system of its own. They have an
// address and bytes, but no path.
import { basename } from 'node:path/posix';
import { VSBuffer } from 'vs/base/common/buffer.js';

export function notebookProviders({ files, limit }) {
  async function read(uri) {
    const { value } = await files().readFile(uri, { limits: { size: limit } });
    return Buffer.from(value.buffer);
  }
  return {
    read,
    exists: uri => files().exists(uri),
    /** Nothing that somebody else wrote in the meantime gets lost without a question. */
    async write(book, data, overwrite) {
      const { uri } = book;
      if (data.length > limit) throw new Error('Serialized notebook exceeds 64 MiB');
      if (await files().exists(uri)) {
        if ((await files().stat(uri)).readonly) throw new Error('Notebook is read-only');
        if (!overwrite && !(book.saved && (await read(uri)).equals(book.saved))) {
          throw Object.assign(new Error('Notebook changed on disk. Save cancelled.'), { newer: true });
        }
      }
      if (book.closed) throw new Error('Notebook closed during save');
      await files().writeFile(uri, VSBuffer.wrap(data));
      book.saved = data;
      book.base = undefined;
    },
    title: uri => basename(uri.path) || uri.toString(),
  };
}
