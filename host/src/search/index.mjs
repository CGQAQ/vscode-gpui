import { URI } from 'vs/base/common/uri.js';
import { localFiles } from './files.mjs';
import { searchProviders } from './providers.mjs';
import { textSearch } from './text.mjs';

export function createSearch({ workspace, configuration, docs, ext }) {
  const virtual = searchProviders(ext);
  const findText = textSearch({ workspace, configuration, docs, ext });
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
    $startFileSearch: findFiles,
    $startTextSearch(query, folder, options, requestId, token) {
      if (folder && folder.scheme !== 'file') return virtual.run(folder, options, token, query, requestId);
      return findText(query, folder, options, requestId, token);
    },
    async $checkExists(folders, includes, token) {
      for (const folder of folders) {
        const found = await findFiles(folder, { includePattern: includes, maxResults: 1 }, token);
        if (found.length) return true;
      }
      return false;
    },
  };
  return { methods, service: virtual.service };
}
