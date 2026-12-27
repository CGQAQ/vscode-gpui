// Searches in folders that are not on this computer. VS Code's own builder
// makes the queries from the settings and the fields of a search. On another
// computer, its extension host answers them with ripgrep. In the folder of an
// extension only an extension can, and many can't.
import { homedir } from 'node:os';
import { raceCancellationError, raceTimeout } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isCancellationError } from 'vs/base/common/errors.js';
import { OperatingSystem } from 'vs/base/common/platform.js';
import { ExtUri } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { WorkbenchState } from 'vs/platform/workspace/common/workspace.js';
import { FileSystemProviderCapabilities } from 'vs/platform/files/common/files.js';
import { ownScheme } from '../remote/authorities.mjs';
import { QueryBuilder } from 'vs/workbench/services/search/common/queryBuilder.js';
import { createQueryResourceFilter, deserializeSearchError } from 'vs/workbench/services/search/common/search.js';
import { filesExclude, searchExclude } from './files.mjs';
import { NOBODY, PATIENCE } from './providers.mjs';

const remote = 'vscode-remote';
// An extension that provides files has started before anybody searches in them.
const SOON = 1500;

/**
 * `virtual` knows who can search. `provided` is there for a window whose
 * folders are on this computer or come from extensions: the files, and how to
 * wake an extension that searches.
 */
export function searchThere({ workspace, configuration, virtual, ext, send, provided, readCells }) {
  const active = new Map(), known = Promise.withResolvers(), unable = new Set();
  let server;
  if (provided) {
    server = { userHome: URI.file(homedir()) };
    known.resolve();
  }
  const isOurs = uri => provided ? uri.scheme !== 'file' : uri.scheme === remote;
  const minds = uri => provided ? provided.files().hasCapability(uri, FileSystemProviderCapabilities.PathCaseSensitive) : server?.os === OperatingSystem.Linux;
  const own = () => workspace.folders.filter(({ uri }) => isOurs(uri));

  const folderOf = uri => workspace.folders.filter(folder => extUri.isEqualOrParent(uri, folder.uri)).sort((a, b) => b.uri.path.length - a.uri.path.length)[0] ?? null;

  /** Each of several folders can leave out something else. */
  function getValue({ resource } = {}) {
    const own = configuration.folders[resource && folderOf(resource)?.index]?.[1];
    const { files, search, ...rest } = configuration.defaults.merge(configuration.userLocal, configuration.userRemote, configuration.workspace, ...own ? [own] : []).contents;
    return { ...rest, files: { ...files, exclude: { ...filesExclude, ...files?.exclude } }, search: { ...search, exclude: { ...searchExclude, ...search?.exclude } } };
  }
  /** The settings of the folder come together with the server. */
  async function ready(token) {
    await raceTimeout(raceCancellationError(known.promise, token), PATIENCE);
    if (!server) throw new Error(NOBODY);
  }
  const extUri = new ExtUri(uri => !minds(uri));
  const builder = new QueryBuilder({ getValue }, {
    getWorkspace: () => ({ folders: workspace.folders }), getWorkbenchState: () => [WorkbenchState.EMPTY, WorkbenchState.FOLDER][workspace.folders.length] ?? WorkbenchState.WORKSPACE,
    getWorkspaceFolder: folderOf,
  }, { groups: [] }, { trace() {} }, { get defaultUriScheme() { return provided ? ownScheme() ?? 'file' : remote; }, get resolvedUserHome() { return server?.userHome; } }, { extUri });

  /** The builder doesn't know that a file system over there can have other rules than the one here. */
  const rules = options => ({ ignoreGlobCase: !own().some(({ uri }) => minds(uri)), ...options });
  const uris = given => given ? [URI.revive(given)] : own().map(({ uri }) => uri);

  async function isAble(kind, scheme, token) {
    if (!provided) return true;
    await provided.wake(scheme);
    // It can still come, but not every search waits for it.
    const name = kind + ' ' + scheme;
    const able = await virtual.has(kind, scheme, token, unable.has(name) ? 0 : SOON);
    unable[able ? 'delete' : 'add'](name);
    return able;
  }
  /** Ask for each scheme by itself, as VS Code does. A place that the fields name can also be on this computer. */
  async function ask(kind, query, token, report) {
    const folders = query.folderQueries.filter(({ folder }) => isOurs(folder));
    const schemes = [...new Set(folders.map(({ folder }) => folder.scheme))];
    const ends = await Promise.all(schemes.map(async scheme => await isAble(kind, scheme, token)
      && virtual[kind](scheme, { ...query, folderQueries: folders.filter(({ folder }) => folder.scheme === scheme) }, token, report)));
    const done = ends.filter(Boolean);
    return { limitHit: done.some(({ limitHit }) => limitHit), messages: done.flatMap(({ messages }) => messages), unable: schemes.filter((_, ix) => !ends[ix]) };
  }

  const methods = {
    async files(given, options, token) {
      await ready(token);
      const found = [];
      await ask('files', builder.file(uris(given), options), token, batch => { found.push(...batch); });
      return found;
    },
    async text(pattern, given, options, requestId, token) {
      await ready(token);
      const query = builder.text(pattern, uris(given), options);
      return ask('text', query, token, match => ext.ExtHostWorkspace.$handleTextSearchResult(match, requestId));
    },
    async exists(given, includes, token) {
      await ready(token);
      const query = builder.file(given.map(uri => URI.revive(uri)), { includePattern: includes, exists: true });
      return (await ask('files', query, token, () => {})).limitHit;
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
    const { limitHit, messages, unable } = await ask('text', query, token, ({ resource, results }) => {
      send({ type: 'foundThere', id, path: resource.toString(), lines: results.map(piece) });
    });
    return { paths, unable, limited: limitHit, notes: messages.map(({ text }) => text) };
  }

  /** With `include` and `exclude`, these are the files that a search reads. */
  async function names({ id, ignored, include, exclude }, token) {
    const fields = include === undefined ? {} : { includePattern: include, excludePattern: [{ pattern: exclude }], expandPatterns: true, disregardExcludeSettings: ignored || undefined };
    const { unable } = await ask('files', builder.file(own(), rules({ disregardIgnoreFiles: ignored || undefined, ...fields })), token, batch => { send({ type: 'namesThere', id, paths: pathsOf(batch) }); });
    return { unable };
  }

  /** The cells of notebooks that no editor shows. */
  async function cells({ id, files }, token) {
    await readCells(files, token, (path, cells) => send({ type: 'cellsThere', id, path, cells }));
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
    /** Whether this can search in a folder that an extension names, or in any without one. */
    has: uri => uri ? isOurs(uri) && (!provided || !!folderOf(URI.revive(uri))) : !provided || own().length > 0,
    /** Whether no folder of the window is on this computer. */
    isAlone: () => !provided || (own().length > 0 && own().length === workspace.folders.length),
    joined({ environment }) {
      server = environment;
      known.resolve();
    },
    events: {
      // Other events don't wait for an answer.
      searchThere(event) { void answer(event, lines); },
      listThere(event) { void answer(event, names); },
      readNotebooks(event) { void answer(event, cells); },
      forgetSearch({ id }) { active.get(id)?.cancel(); },
    },
  };
}
