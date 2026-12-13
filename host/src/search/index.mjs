import { URI } from 'vs/base/common/uri.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { localFiles } from './files.mjs';
import { searchProviders } from './providers.mjs';
import { textSearch } from './text.mjs';

export function createSearch({ workspace, configuration, docs, ext, semantic }) {
  const virtual = searchProviders(ext, semantic);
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

  const methods = {
    $startFileSearch(folder, options, token) {
      if (folder && folder.scheme !== 'file') return virtual.run(folder, options, token);
      return local(token, async current => {
        const files = await findFiles(folder, options, current);
        return current.isCancellationRequested ? [] : files;
      });
    },
    $startTextSearch(query, folder, options, requestId, token) {
      if (folder && folder.scheme !== 'file') return virtual.run(folder, options, token, query, requestId);
      return local(token, current => findText(query, folder, options, requestId, current));
    },
    $checkExists(folders, includes, token) {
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
    methods, service: virtual.service,
    cancelLocal() { for (const source of active) source.cancel(); },
  };
}
