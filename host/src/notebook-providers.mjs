// Notebooks that an extension keeps in a file system of its own. They have an
// address and bytes, but no path.
import { basename } from 'node:path/posix';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { extUri, extUriIgnorePathCase } from 'vs/base/common/resources.js';
import { FileOperation, FileSystemProviderCapabilities as Caps } from 'vs/platform/files/common/files.js';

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
    /** Save As makes a new file, and leaves one that is there as it is. */
    async create(uri, { book, bytes, versionId, revision }) {
      if (await files().exists(uri)) throw new Error('Destination already exists. Choose a new notebook name.');
      if (book.closed || versionId !== book.versionId || revision !== book.revision) throw new Error('Notebook changed during Save As. Try again.');
      await files().createFile(uri, VSBuffer.wrap(bytes), { overwrite: false });
    },
    title: uri => basename(uri.path) || uri.toString(),
    /** Open notebooks go along when their files get other names. */
    follow(books, { moved, gone }) {
      files().onDidRunOperation(({ operation, resource, target }) => {
        if (![FileOperation.MOVE, FileOperation.DELETE].includes(operation) || resource.scheme === 'file') return;
        const paths = files().hasProvider(resource) && files().hasCapability(resource, Caps.PathCaseSensitive) ? extUri : extUriIgnorePathCase;
        for (const book of [...books.values()]) {
          if (!book.provided || !paths.isEqualOrParent(book.uri, resource)) continue;
          const rest = paths.relativePath(resource, book.uri);
          if (operation === FileOperation.MOVE) moved(book, rest ? paths.joinPath(target.resource, rest) : target.resource);
          else gone(book);
        }
      });
    },
  };
}
