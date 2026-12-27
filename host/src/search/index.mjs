import { URI } from 'vs/base/common/uri.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { localFiles } from './files.mjs';
import { searchProviders } from './providers.mjs';
import { textSearch } from './text.mjs';
import { searchThere } from './there.mjs';

/** `place` has the folders of the window that are not on this computer. */
export function createSearch({ workspace, configuration, docs, ext, semantic, send, place }) {
  const virtual = searchProviders(ext, semantic);
  const there = searchThere({ ...place, configuration, virtual, ext, send });
  const isThere = folder => there.has(folder);
  const findText = textSearch({ workspace, configuration, docs, ext });
  const active = new Set();
  async function local(token, fn) {
    const source = new CancellationTokenSource(token);
    active.add(source);
    try { return await fn(source.token); }
    finally {
      active.delete(source);
      source.dispose();
    }
  }
  async function findFiles(folder, options, token) {
    if (folder && folder.scheme !== 'file') return virtual.run(folder, options, token);
    const files = [];
    const limit = options.maxResults ?? Infinity;
    if (limit <= 0) return files;
    for await (const { path } of localFiles(workspace, configuration, folder, options, token)) {
      files.push(URI.file(path));
      if (files.length >= limit) break;
    }
    return files;
  }
  /** Without a folder, those here and those elsewhere can both be meant. */
  const everywhere = async (folder, here, elsewhere) => (await Promise.all([
    !folder && there.isAlone() ? [] : here(), !folder && isThere() ? elsewhere() : []])).flat();

  const methods = {
    $startFileSearch(folder, options, token) {
      if (folder && isThere(folder)) return there.files(folder, options, token);
      if (folder && folder.scheme !== 'file') return virtual.run(folder, options, token);
      return local(token, async current => {
        const files = await everywhere(folder, () => findFiles(folder, options, current), () => there.files(folder, options, current));
        return current.isCancellationRequested ? [] : files.slice(0, options.maxResults ?? Infinity);
      });
    },
    $startTextSearch(query, folder, options, requestId, token) {
      if (folder && isThere(folder)) return there.text(query, folder, options, requestId, token);
      if (folder && folder.scheme !== 'file') return virtual.run(folder, options, token, query, requestId);
      return local(token, async current => {
        const ends = await everywhere(folder, () => findText(query, folder, options, requestId, current), () => there.text(query, folder, options, requestId, current));
        return { limitHit: ends.some(({ limitHit }) => limitHit), messages: ends.flatMap(({ messages }) => messages ?? []) };
      });
    },
    $checkExists(folders, includes, token) {
      if (folders.length && folders.every(isThere)) return there.exists(folders, includes, token);
      return local(token, async current => {
        for (const folder of folders) {
          const found = await findFiles(folder, { includePattern: includes, maxResults: 1 }, current);
          if (current.isCancellationRequested) return false;
          if (found.length) return true;
        }
        return false;
      });
    },
  };
  return {
    methods, there, service: virtual.service,
    cancelLocal() { for (const source of active) source.cancel(); },
  };
}
