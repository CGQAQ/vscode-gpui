// Searches in the folder of another computer. VS Code's own builder makes the
// queries from the settings and the fields of a search. Its extension host
// over there answers them with ripgrep.
import { raceCancellationError, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isCancellationError } from 'vs/base/common/errors.js';
import { OperatingSystem } from 'vs/base/common/platform.js';
import { ExtUri } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { WorkbenchState } from 'vs/platform/workspace/common/workspace.js';
import { QueryBuilder } from 'vs/workbench/services/search/common/queryBuilder.js';
import { createQueryResourceFilter, deserializeSearchError } from 'vs/workbench/services/search/common/search.js';
import { filesExclude, searchExclude } from './files.mjs';
import { NOBODY, PATIENCE } from './providers.mjs';

const scheme = 'vscode-remote';

/** `folder` is the one of the window, and `virtual` knows who can search. */
export function searchThere({ folder, configuration, virtual, ext, send }) {
  const folders = folder ? [{ uri: URI.parse(folder.uri, true), name: folder.name, index: 0 }] : [];
  const active = new Map(), known = Promise.withResolvers();
  let server;

  function getValue() {
    const { files, search, ...rest } = configuration.defaults.merge(configuration.userLocal, configuration.workspace).contents;
    return { ...rest, files: { ...files, exclude: { ...filesExclude, ...files?.exclude } }, search: { ...search, exclude: { ...searchExclude, ...search?.exclude } } };
  }
  /** The settings of the folder come together with the server. */
  async function ready(token) {
    await raceTimeout(raceCancellationError(known.promise, token), PATIENCE);
    if (!server) throw new Error(NOBODY);
  }
  const extUri = new ExtUri(() => server?.os !== OperatingSystem.Linux);
  const builder = new QueryBuilder({ getValue }, {
    getWorkspace: () => ({ folders }), getWorkbenchState: () => folders.length ? WorkbenchState.FOLDER : WorkbenchState.EMPTY,
    getWorkspaceFolder: uri => folders.find(one => extUri.isEqualOrParent(uri, one.uri)) ?? null,
  }, { groups: [] }, { trace() {} }, { defaultUriScheme: scheme, get resolvedUserHome() { return server?.userHome; } }, { extUri });

  /** The builder doesn't know that a file system over there can have other rules than the one here. */
  const rules = options => ({ ignoreGlobCase: server?.os !== OperatingSystem.Linux, ...options });
  const uris = given => given ? [URI.revive(given)] : folders.map(({ uri }) => uri);

  const methods = {
    async files(given, options, token) {
      await ready(token);
      const found = [];
      await virtual.files(scheme, builder.file(uris(given), options), token, batch => { found.push(...batch); });
      return found;
    },
    async text(pattern, given, options, requestId, token) {
      await ready(token);
      const query = builder.text(pattern, uris(given), options);
      return virtual.text(scheme, query, token, match => ext.ExtHostWorkspace.$handleTextSearchResult(match, requestId));
    },
    async exists(given, includes, token) {
      await ready(token);
      const query = builder.file(given.map(uri => URI.revive(uri)), { includePattern: includes, exists: true });
      return !!(await virtual.files(scheme, query, token, () => {})).limitHit;
    },
  };

  const pathsOf = matches => matches.map(uri => uri.toString());

  /** The lines of a file as numbers and texts, because a search can find many. Only `line` counts from 1. */
  const piece = ({ previewText, rangeLocations, text, lineNumber }) => rangeLocations ? { text: previewText, found: rangeLocations.map(({ source, preview }) =>
    [source, preview].flatMap(at => [at.startLineNumber, at.startColumn, at.endLineNumber, at.endColumn])) } : { text, line: lineNumber };

  async function lines({ id, query: { pattern, include, exclude, all, open, onlyOpen, context, most, smartCase } }, token) {
    const query = builder.text(pattern, uris(), rules({
      includePattern: include, excludePattern: [{ pattern: exclude }], expandPatterns: true, isSmartCase: smartCase, maxResults: most,
      disregardIgnoreFiles: all || undefined, disregardExcludeSettings: all || undefined,
      previewOptions: { matchLines: 1, charsPerLine: 1000 }, surroundingContext: context || undefined,
    }));
    // The window has the texts of these, which nobody may have saved.
    const included = createQueryResourceFilter(query);
    const paths = open.filter(uri => included(URI.parse(uri, true)));
    if (onlyOpen) return { paths };
    const { limitHit, messages } = await virtual.text(scheme, query, token, ({ resource, results }) => {
      send({ type: 'foundThere', id, path: resource.toString(), lines: results.map(piece) });
    });
    return { paths, limited: !!limitHit, notes: messages.map(({ text }) => text) };
  }

  async function names({ id }, token) {
    await virtual.files(scheme, builder.file(folders, rules()), token, batch => { send({ type: 'namesThere', id, paths: pathsOf(batch) }); });
    return {};
  }

  async function answer(event, find) {
    const source = new CancellationTokenSource();
    active.set(event.id, source);
    let result;
    try {
      await ready(source.token);
      result = await find(event, source.token);
    }
    catch (error) { if (!isCancellationError(error)) result = { error: deserializeSearchError(error).message }; }
    active.delete(event.id);
    source.dispose();
    if (result && !source.token.isCancellationRequested) send({ type: 'searchedThere', id: event.id, ...result });
  }

  return {
    ...methods,
    joined({ environment }) {
      server = environment;
      known.resolve();
    },
    events: {
      // Other events don't wait for an answer.
      searchThere(event) { void answer(event, lines); },
      listThere(event) { void answer(event, names); },
      forgetSearch({ id }) { active.get(id)?.cancel(); },
    },
  };
}
