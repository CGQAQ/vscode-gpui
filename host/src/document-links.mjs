import { stat } from 'node:fs/promises';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { computeLinks } from 'vs/editor/common/languages/linkComputer.js';
import { EditPositions } from './text-edits.mjs';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';
import { say } from './words.mjs';

// Merge providers in selector priority order. An extension's link replaces
// automatic detection even when only part of their ranges overlaps.
function merge(older, preferred) {
  const result = [];
  let i = 0;
  for (const next of preferred) {
    while (i < older.length) {
      const previous = older[i];
      if (!Range.areIntersectingOrTouching(previous.link.range, next.link.range)) {
        if (previous.start > next.start) break;
        result.push(previous);
      }
      ++i;
    }
    result.push(next);
  }
  return result.concat(older.slice(i));
}

function automatic(text) {
  if (!text.includes('://')) return [];
  const lines = text.split(/\r\n|\r|\n/);
  return computeLinks({ getLineCount: () => lines.length, getLineContent: i => lines[i - 1] });
}

function target(url) {
  try {
    return typeof url === 'string' ? URI.parse(url, true) : URI.revive(url);
  } catch { return undefined; }
}

function clean(text) {
  return typeof text === 'string' ? text.slice(0, 512)
    .replace(/[\u0000-\u001f\u007f-\u009f\u2028-\u202e\u2066-\u2069]/g, ' ').toWellFormed().trim() : '';
}

function selection(fragment) {
  const m = /^L?(\d+)(?:,(\d+))?(?:-L?(\d+)(?:,(\d+))?)?$/.exec(fragment);
  if (!m) return;
  const pos = (line, column) => ({ line: Number(line) - 1, character: Number(column ?? 1) - 1 });
  const anchor = pos(m[1], m[2]);
  const activePosition = m[3] ? pos(m[3], m[4]) : anchor;
  if ([anchor, activePosition].every(p => Object.values(p).every(n => Number.isSafeInteger(n) && n >= 0))) {
    return { anchor, activePosition };
  }
}

/** The options for a file with a place, as in `file.js#L12`. */
export function placeOf({ fragment }) {
  const { anchor, activePosition } = selection(fragment ?? '') ?? {};
  return anchor && [undefined, { selection: {
    startLineNumber: anchor.line + 1, startColumn: anchor.character + 1,
    endLineNumber: activePosition.line + 1, endColumn: activePosition.character + 1,
  } }];
}

export function createDocumentLinks({ ext, docs, activate, providers, configuration, send, execute, virtual, openLink }) {
  const features = ext.ExtHostLanguageFeatures;
  const registry = new Map();
  const sessions = new Map();
  function enabled(doc) {
    return documentSettings(configuration, doc).getValue('editor.links') !== false;
  }

  function fresh({ path, languageId, text, version }) {
    const current = docs.get(path);
    return current?.version === version && current.languageId === languageId && current.text === text;
  }

  function release(lists) {
    for (const [handle, id] of lists) features.$releaseDocumentLinks(handle, id).catch(console.warn);
  }

  function stop(path) {
    const state = sessions.get(path);
    if (!state) return;
    sessions.delete(path);
    state.source.dispose(true);
    release(state.lists);
  }

  function cancel() {
    for (const path of sessions.keys()) stop(path);
  }

  function refresh() {
    cancel();
    send({ type: 'refreshDocumentLinks' });
  }

  async function query(doc, token, lists, native) {
    await activate('onLanguage:' + doc.languageId);
    if (token.isCancellationRequested || !fresh(doc)) return [];
    const uri = resourceOf(doc.path);
    const positions = new EditPositions(doc.text);
    const entries = (links, handle) => {
      const values = [];
      for (const link of links) {
        const r = link?.range;
        if (!r || !link.url && !link.cacheId) continue;
        try {
          const start = positions.offset(r.startLineNumber, r.startColumn);
          const end = positions.offset(r.endLineNumber, r.endColumn);
          if (start < end) values.push({ handle, link, start, end });
        } catch { continue; }
        if (native && values.length >= 5000) break;
      }
      return values.sort((a, b) => a.start - b.start || a.end - b.end);
    };
    const groups = await Promise.all(providers(registry, doc).map(async handle => {
      try {
        const list = await features.$provideDocumentLinks(handle, uri, token);
        if (list?.cacheId != null) {
          if (token.isCancellationRequested) release([[handle, list.cacheId]]);
          else lists.push([handle, list.cacheId]);
        }
        if (!token.isCancellationRequested && registry.has(handle) && Array.isArray(list?.links)) {
          return entries(list.links, handle);
        }
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
      return [];
    }));
    if (token.isCancellationRequested || !fresh(doc)) return [];
    const links = groups.reverse().reduce(merge, entries(automatic(doc.text)));
    return native ? links.slice(0, 5000) : links;
  }

  async function resolve(entry, token) {
    if (!entry.link.url && entry.link.cacheId && registry.has(entry.handle)) {
      const resolved = await features.$resolveDocumentLink(entry.handle, entry.link.cacheId, token);
      if (resolved?.url) entry.link = { ...entry.link, url: resolved.url };
    }
    return entry.link;
  }

  async function request({ session, path, version }) {
    const doc = docs.get(path);
    const reply = { type: 'documentLinks', session, path, version, items: [] };
    if (!doc || doc.version !== version) return send(reply);
    stop(path);
    if (!enabled(doc)) return send(reply);
    const state = { session, doc, source: new CancellationTokenSource(), lists: [], entries: [] };
    sessions.set(path, state);
    try {
      state.entries = await query(doc, state.source.token, state.lists, true);
      if (sessions.get(path) !== state) return;
      reply.items = state.entries.map(({ link: { range } }) => ({
        start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
        end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
      }));
    } finally {
      if (sessions.get(path) === state) {
        if (!state.entries.length) stop(path);
        send(reply);
      }
    }
  }

  function hover(path, position) {
    const state = sessions.get(path);
    if (!state || !fresh(state.doc)) return;
    const entry = state.entries.find(({ link: { range } }) => Range.containsPosition(range, position)
      && !(position.lineNumber === range.endLineNumber && position.column === range.endColumn));
    if (!entry) return;
    const shortcut = process.platform === 'darwin' ? 'Cmd+click' : 'Ctrl+click';
    const label = clean(entry.link.tooltip) || say('Follow link');
    const uri = clean(target(entry.link.url)?.toString(true));
    // Show extension text literally, never as a navigable Markdown command.
    const text = (label + ' (' + shortcut + ')' + (uri ? ' · ' + uri : '')).replace(/[\\\x60*_[\]()<>!#|]/g, '\\$&');
    return { text, range: entry.link.range };
  }

  async function run({ path, session, index, beside }) {
    const state = sessions.get(path);
    if (!state || state.session !== session || !Number.isInteger(index) || !fresh(state.doc)) return;
    const entry = state.entries[index];
    if (!entry) return;
    const token = state.source.token;
    const warn = text => send({ type: 'message', level: 'warning', text });
    let link;
    try {
      link = await resolve(entry, token);
    } catch (error) {
      if (!token.isCancellationRequested) throw error;
      return;
    }
    if (sessions.get(path) !== state || !fresh(state.doc)) return;
    const uri = target(link.url);
    if (!uri) return warn('Could not resolve this link.');
    // Use the existing browser consent prompt and normal custom/virtual editors.
    // Never turn text from a document into an executable command.
    if (['https', 'http', 'mailto', 'code-gpui'].includes(uri.scheme)) return openLink(uri, beside, token);
    if (uri.scheme !== 'file' && !virtual.supports(uri.scheme)) return warn('Unsupported document link.');
    if (uri.scheme === 'file' && (uri.authority || !uri.path.startsWith('/') || /^\/[\\/]/.test(uri.path))) {
      return warn('Only local file links are supported.');
    }
    const isFolder = uri.scheme === 'file' && (await stat(uri.fsPath).catch(() => undefined))?.isDirectory();
    if (isFolder) return execute('revealInExplorer', [uri]);
    const opened = await execute('vscode.open', [uri, [beside ? -2 : undefined, { pinned: false }]]);
    const range = uri.scheme === 'file' && selection(uri.fragment);
    if (range && typeof opened === 'string' && docs.has(opened)) {
      send({ type: 'selection', path: opened, ...range });
    }
  }

  return {
    services: {
      $registerDocumentLinkProvider(handle, selector) {
        registry.set(handle, selector);
        refresh();
      },
    },
    unregister(handle) { if (registry.delete(handle)) refresh(); },
    request, hover, run, cancel, refresh,
    dismiss({ path, session }) { if (sessions.get(path)?.session === session) stop(path); },
    invalidate() {
      for (const [path, state] of sessions) if (!fresh(state.doc)) stop(path);
    },
    async execute(resource, resolveCount) {
      const uri = URI.revive(resource);
      const doc = docs.at(uri);
      if (!doc) return [];
      const lists = [];
      try {
        const entries = await query(doc, CancellationToken.None, lists, false);
        // VS Code applies itemResolveCount to the first N links, including eager links.
        if (typeof resolveCount === 'number') {
          for (const entry of entries.slice(0, Math.max(0, resolveCount))) await resolve(entry, CancellationToken.None);
        }
        return entries.map(entry => entry.link);
      } finally { release(lists); }
    },
  };
}
