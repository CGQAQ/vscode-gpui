// A separate, opt-in search. Ordinary workspace searches never dispatch
// queries to these providers, even when one claims the file scheme.
import { realpath, stat } from 'node:fs/promises';
import { isAbsolute, relative, sep } from 'node:path';
import { raceCancellationError } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isCancellationError } from 'vs/base/common/errors.js';
import { evaluateExcludeTreeEntry, parseExcludeExpression } from 'vs/base/common/glob.js';
import { URI } from 'vs/base/common/uri.js';
import { QueryType } from 'vs/workbench/services/search/common/search.js';
import { localProgressId } from '../ui-native.mjs';
import { say } from '../words.mjs';
import { isWithin } from '../workspace.mjs';
import { settings } from './files.mjs';

export const semanticCommand = 'workbench.action.semanticSearch';
const title = 'Find with AI Text Provider';
const limit = 100;
const unsafe = /[\p{Cc}\p{Bidi_Control}\u2028\u2029]/u;
const clean = (text, max) => typeof text === 'string' && text.length <= max
  && text.isWellFormed() && !unsafe.test(text) && text.trim();

function local(uri) {
  return uri?.scheme === 'file' && !uri.authority && !uri.query && !uri.fragment &&
    !unsafe.test(uri.fsPath) && isAbsolute(uri.fsPath) && !/^[/\\]{2}/.test(uri.fsPath) &&
    !uri.path.split('/').some(part => part === '..' || part === '.');
}

// Provider results are suggestions, never open grants. Reject links (including
// linked parents), out-of-scope files, and replacements while picking a row.
async function identity(uri, directory) {
  try {
    if (!local(uri) || relative(uri.fsPath, await realpath(uri.fsPath))) return;
    const value = await stat(uri.fsPath, { bigint: true });
    if (directory ? value.isDirectory() : value.isFile()) {
      return directory ? value.dev + ':' + value.ino : [value.dev, value.ino, value.size, value.mtimeNs].join(':');
    }
  } catch { /* Missing, inaccessible or invalid paths are not actionable. */ }
}

// Code - OSS filters each reported file. Providers can still report files
// below an excluded directory without traversing it (e.g. a cached index).
function included(search, path) {
  if (path.length > 32768 || !isWithin(search.base, path)) return false;
  const parts = relative(search.base, path).split(sep);
  if (parts.length > 128) return false;
  let hidden = false, prefix = '';
  for (const [index, basename] of parts.entries()) {
    prefix += (prefix ? '/' : '') + basename;
    const decision = evaluateExcludeTreeEntry(search.rules, {
      path: prefix, basename, isDirectory: index + 1 < parts.length, isParentExcluded: hidden,
    });
    if (!decision.isVisited) return false;
    hidden = decision.isExcluded;
  }
  return true;
}

function selection(range) {
  if (!range) return;
  const { startLineNumber: a, startColumn: b, endLineNumber: c, endColumn: d } = range;
  if (![a, b, c, d].every(x => Number.isSafeInteger(x) && x >= 0 && x < 0x7fffffff)) return;
  if (a > c || (a === c && b > d)) return;
  // ISearchRange is zero-based. The text editor consumes one-based ranges.
  return { startLineNumber: a + 1, startColumn: b + 1, endLineNumber: c + 1, endColumn: d + 1 };
}

export function createSemanticSearch({ ext, extensions, workspace, configuration, docs,
  activate, trusted, request, send, ui }) {
  const owners = new Set(extensions.filter(e => !e.isBuiltin && e.enabledApiProposals?.includes('aiTextSearchProvider') &&
    e.enabledApiProposals.includes('textSearchProvider2')).map(e => e.identifier.value).filter(id => /^[\w.-]+$/.test(id)));
  const api = ext.ExtHostSearch;
  const progress = ui.services.MainThreadProgress;
  let provider, pending, session = 0;
  function cancel() { pending?.source.cancel(); }
  function active(handle, id) {
    if (provider && pending && provider.handle === handle && pending.entry === provider &&
        !pending.source.token.isCancellationRequested && pending.search?.id === id) return pending.search;
  }
  function keyword(handle, id, result) {
    const search = active(handle, id);
    if (!search || search.keywords.size >= 10) return;
    const word = clean(result?.keyword, 128);
    if (word) search.keywords.add(word);
  }
  function matches(handle, id, batch) {
    const search = active(handle, id);
    if (!search || !Array.isArray(batch)) return;
    for (const match of batch) {
      if (!match?.resource || !Array.isArray(match.results)) continue;
      const uri = URI.revive(match.resource);
      if (!local(uri) || !included(search, uri.fsPath)) continue;
      for (const item of match.results) {
        // Context lines have no source range and cannot be opened as matches.
        if (!Array.isArray(item?.rangeLocations)) continue;
        const preview = typeof item.previewText === 'string'
          ? item.previewText.slice(0, 240).replace(/[\p{Cc}\p{Bidi_Control}\u2028\u2029]+/gu, ' ').trim() : '';
        for (const location of item.rangeLocations) {
          if (search.rows.length >= limit) return;
          const range = selection(location?.source);
          if (range) search.rows.push({ uri, range, preview });
        }
      }
    }
  }

  async function run() {
    cancel();
    const job = pending = { source: new CancellationTokenSource() };
    const { token } = job.source;
    const current = () => pending === job && !token.isCancellationRequested;
    const notify = (text, level = 'warn') => {
      if (current()) send({ type: 'message', level, text });
    };
    async function pick(placeholder, items, heading = title) {
      const reply = await request({ type: 'pick', title: heading, placeholder, items,
        options: { matchDescription: true },
      }, token);
      if (reply.ok && Number.isSafeInteger(reply.value)) return items[reply.value];
    }
    async function bounded(promise) {
      const timeout = setTimeout(() => {
        notify('The search provider timed out.');
        job.source.cancel();
      }, 60000);
      try { return await raceCancellationError(promise, token); }
      finally { clearTimeout(timeout); }
    }
    try {
      await bounded(activate('onSearch:file'));
      const entry = job.entry = provider;
      if (!entry) return notify('No AI text search provider is registered for local files.');
      const { owner, handle } = entry;
      const name = clean(await bounded(api.$getAIName(handle)), 80) || 'AI';
      const roots = workspace.folders.filter(folder => local(folder.uri));
      if (!roots.length) return notify('Open a trusted local workspace folder to search.');
      const choice = roots.length === 1 ? { handle: 0 } : await pick('Choose one workspace folder',
        roots.map(({ uri, name }, handle) => ({ handle, label: name, description: uri.fsPath })));
      if (!choice) return;
      const root = roots[choice.handle], folder = root.uri;
      const stamp = await identity(folder, true);
      async function valid() {
        if (!current()) return false;
        if (!stamp || !workspace.folders.includes(root) || !await trusted(folder) || await identity(folder, true) !== stamp) {
          notify('The selected workspace folder changed or is no longer trusted.');
          return false;
        }
        return current();
      }
      if (!await valid()) return;
      const input = await request({ type: 'pick', title, placeholder: 'Describe what to find',
        options: { prompt: owner + ' · ' + name },
      }, token);
      if (!input.ok) return;
      let query = clean(input.value, 1024);
      if (!query) return notify('Enter a search query of up to 1,024 characters on one line.');
      while (current()) {
        const answer = await raceCancellationError(ui.modalMessage('warn', 'Share this search with ' + owner + '?',
          ['Provider ' + owner + ' · ' + name, 'Folder ' + folder.fsPath, 'Query ' + query,
            'This extension may send your query and workspace content to an external service.'].join('\n'),
          [{ handle: 0, title: say('Cancel'), isCloseAffordance: true }, { handle: 1, title: say('Allow Once') }], token), token);
        if (answer !== 1 || !await valid()) return;
        const config = settings(configuration, root, {});
        const rules = parseExcludeExpression(config.excludes, { trimForExclusions: true });
        const search = job.search = { id: ++session, base: folder.fsPath, rules, rows: [], keywords: new Set() };
        job.progress = localProgressId();
        progress.$startProgress(job.progress, { title: 'Searching · ' + owner, cancellable: true });
        const rows = [];
        let result;
        try {
          result = await bounded(api.$provideAITextSearchResults(handle, search.id, {
            type: QueryType.aiText, contentPattern: query, maxResults: limit,
            previewOptions: { matchLines: 1, charsPerLine: 240 }, excludePattern: config.excludes,
            folderQueries: [{ folder, ignoreSymlinks: true, disregardIgnoreFiles: !config.ignore,
              disregardParentIgnoreFiles: true, disregardGlobalIgnoreFiles: true }],
          }, token));
          job.search = undefined;
          for (const row of search.rows) {
            if (!current()) return;
            const file = await identity(row.uri, false);
            if (file) rows.push({ ...row, file });
          }
        } finally {
          job.search = undefined;
          progress.$progressEnd(job.progress);
          job.progress = undefined;
        }
        if (!await valid()) return;
        const items = rows.map(({ uri, range, preview }, handle) => ({
          handle, label: relative(folder.fsPath, uri.fsPath) + ':' + range.startLineNumber + ':' + range.startColumn,
          description: preview,
        }));
        const keywords = [...search.keywords];
        for (const word of keywords) items.push({ handle: items.length, label: word, description: 'Search this keyword…' });
        if (!items.length) return notify('No matching files or suggested keywords.', 'info');
        const item = await pick('Open a match or search a suggested keyword', items,
          name + ' Results · ' + owner + (result?.limitHit ? ' (limit reached)' : ''));
        if (!item || !await valid()) return;
        const row = rows[item.handle];
        if (row) {
          if (await identity(row.uri, false) !== row.file) return notify('This result changed. Search again to open it.');
          if (current()) await docs.showTextDocument(row.uri, { pinned: false, selection: row.range }, current);
          return;
        }
        // Suggested keywords are untrusted. Require new approval every time.
        query = keywords[item.handle - rows.length];
      }
    } catch (error) {
      // Provider failures can include private query text and workspace paths.
      if (!isCancellationError(error)) notify('The AI text search could not be completed.');
    } finally {
      if (pending === job) pending = undefined;
      job.source.dispose();
    }
  }

  return {
    commands: owners.size ? [{ id: semanticCommand, title: 'Search: ' + title + '...' }] : [],
    run, cancel, matches, keyword,
    register(handle, scheme, owner) {
      if (scheme !== 'file' || !owners.has(owner)) return;
      if (provider) cancel();
      provider = { handle, owner };
    },
    unregister(handle) {
      if (provider?.handle !== handle) return;
      cancel();
      provider = undefined;
    },
    cancelProgress(id) {
      if (!Number.isSafeInteger(id) || pending?.progress !== id) return false;
      cancel();
      return true;
    },
  };
}
