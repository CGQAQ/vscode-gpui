import { asArray } from 'vs/base/common/arrays.js';
import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationError } from 'vs/base/common/errors.js';
import { Emitter, Event } from 'vs/base/common/event.js';
import { URI } from 'vs/base/common/uri.js';
import { QueryType } from 'vs/workbench/services/search/common/search.js';

// The extension host over there starts after the window.
export const PATIENCE = 20000;
export const NOBODY = 'No extension host is running on the other computer that could search there.';

// Explicit RelativePattern bases can target a virtual scheme for which an
// extension registered a provider. The extension host of another computer
// registers one for its files. Keep file: on the native path, even when a
// provider claims that scheme.
export function searchProviders(ext, semantic) {
  const files = new Map(), text = new Map(), sessions = new Map(), added = new Emitter();
  let nextSession = 0;

  function sessionFor(handle, id, providers) {
    const s = sessions.get(id);
    if (s && !s.token.isCancellationRequested && s.handle === handle && providers.get(s.scheme) === handle) return s;
  }
  function add(providers, scheme, handle) {
    providers.set(scheme, handle);
    added.fire();
  }

  const service = {
    $registerFileSearchProvider(handle, scheme) { add(files, scheme, handle); },
    $registerTextSearchProvider(handle, scheme) { add(text, scheme, handle); },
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
      s?.report(batch.filter(uri => uri.scheme === s.scheme).map(uri => URI.revive(uri)));
    },
    $handleTextMatch(handle, session, batch) {
      const s = sessionFor(handle, session, text);
      if (!s) return semantic.matches(handle, session, batch);
      for (const match of batch) {
        if (match.resource?.scheme !== s.scheme) continue;
        s.progress = s.progress.then(() => {
          if (!s.error && sessionFor(handle, session, text)) return s.report({ ...match, resource: URI.revive(match.resource) });
        }).catch(error => { s.error = error; });
      }
    },
  };

  async function ask(providers, handle, scheme, query, token, report) {
    const id = nextSession++, s = { scheme, handle, token, report, progress: Promise.resolve() };
    sessions.set(id, s);
    try {
      const result = await ext.ExtHostSearch[providers === text ? '$provideTextSearchResults' : '$provideFileSearchResults'](handle, id, query, token);
      await s.progress;
      if (s.error) throw s.error;
      return { limitHit: !!result?.limitHit, messages: asArray(result?.messages ?? []) };
    } finally {
      sessions.delete(id);
    }
  }

  /** The provider for a scheme, also if it comes a little later. */
  async function look(providers, scheme, token, patience) {
    const known = () => providers.has(scheme);
    if (!known()) await raceTimeout(raceCancellation(Event.toPromise(Event.filter(added.event, known)), token), patience);
    if (token.isCancellationRequested) throw new CancellationError();
    return providers.get(scheme);
  }
  async function find(providers, scheme, token) {
    const handle = await look(providers, scheme, token, PATIENCE);
    if (handle === undefined) throw new Error(NOBODY);
    return handle;
  }
  const wait = providers => async (scheme, query, token, report) => ask(providers, await find(providers, scheme, token), scheme, query, token, report);

  async function run(folder, options, token, contentPattern, requestId) {
    const { scheme } = folder;
    const providers = contentPattern ? text : files, handle = providers.get(scheme);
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
    if (contentPattern) {
      const { limitHit, messages } = await ask(text, handle, scheme, query, token, match => ext.ExtHostWorkspace.$handleTextSearchResult(match, requestId));
      return { limitHit, message: messages };
    }
    const found = [];
    await ask(files, handle, scheme, query, token, batch => { found.push(...batch); });
    return found.slice(0, maxResults ?? Infinity);
  }

  return {
    service, run, files: wait(files), text: wait(text),
    /** Whether someone can search in the files or the texts of a scheme. */
    async has(kind, scheme, token, patience) { return await look(kind === 'text' ? text : files, scheme, token, patience) !== undefined; },
  };
}
