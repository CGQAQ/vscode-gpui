import { URI } from 'vs/base/common/uri.js';
import { QueryType } from 'vs/workbench/services/search/common/search.js';

// The host only opens local workspaces. Explicit RelativePattern bases can
// still target a virtual scheme for which an extension registered a provider.
// Keep file: on the native path, even when a provider claims that scheme.
export function searchProviders(ext, semantic) {
  const files = new Map(), text = new Map(), sessions = new Map();
  let nextSession = 0;

  function sessionFor(handle, id, providers) {
    const s = sessions.get(id);
    if (s && !s.token.isCancellationRequested && s.handle === handle && providers.get(s.scheme) === handle) return s;
  }

  const service = {
    $registerFileSearchProvider(handle, scheme) { files.set(scheme, handle); },
    $registerTextSearchProvider(handle, scheme) { text.set(scheme, handle); },
    $registerAITextSearchProvider: semantic.register,
    $handleKeywordResult: semantic.keyword,
    $unregisterProvider(handle) {
      semantic.unregister(handle);
      for (const providers of [files, text]) {
        for (const [scheme, id] of providers) if (id === handle) providers.delete(scheme);
      }
    },
    $handleFileMatch(handle, session, batch) {
      const s = sessionFor(handle, session, files);
      if (!s) return;
      for (const uri of batch) {
        if (s.results.length >= s.maxResults) break;
        if (uri.scheme === s.scheme) s.results.push(URI.revive(uri));
      }
    },
    $handleTextMatch(handle, session, batch) {
      const s = sessionFor(handle, session, text);
      if (!s) return semantic.matches(handle, session, batch);
      for (const match of batch) {
        if (match.resource?.scheme !== s.scheme) continue;
        s.progress = s.progress.then(() => {
          if (!s.error && sessionFor(handle, session, text)) {
            return ext.ExtHostWorkspace.$handleTextSearchResult(match, s.requestId);
          }
        }).catch(error => { s.error = error; });
      }
    },
  };

  async function run(folder, options, token, contentPattern, requestId) {
    const { scheme } = folder;
    const handle = (contentPattern ? text : files).get(scheme);
    const empty = contentPattern ? { limitHit: false } : [];
    if (handle === undefined || token.isCancellationRequested || options.maxResults === 0) return empty;
    const { maxResults, ignoreGlobCase, previewOptions, surroundingContext, includePattern,
      fileEncoding, ignoreSymlinks, disregardIgnoreFiles, disregardParentIgnoreFiles, disregardGlobalIgnoreFiles } = options;
    const query = {
      type: contentPattern ? QueryType.Text : QueryType.File,
      folderQueries: [{ folder, fileEncoding, ignoreSymlinks, disregardIgnoreFiles, disregardParentIgnoreFiles, disregardGlobalIgnoreFiles,
        excludePattern: options.excludePattern?.map(({ uri, pattern }) => ({ folder: uri, pattern: { [pattern]: true } })) }],
      includePattern: includePattern ? { [includePattern]: true } : undefined,
      filePattern: options.filePattern, contentPattern, maxResults, ignoreGlobCase, previewOptions, surroundingContext,
    };
    const id = nextSession++;
    const s = { scheme, handle, token, requestId, maxResults: maxResults ?? Infinity, results: [], progress: Promise.resolve() };
    sessions.set(id, s);
    try {
      if (!contentPattern) {
        await ext.ExtHostSearch.$provideFileSearchResults(handle, id, query, token);
        return s.results;
      }
      const result = await ext.ExtHostSearch.$provideTextSearchResults(handle, id, query, token);
      await s.progress;
      if (s.error) throw s.error;
      return { limitHit: !!result.limitHit, message: result.messages };
    } finally {
      sessions.delete(id);
    }
  }

  return { service, run };
}
