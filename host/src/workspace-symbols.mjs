import { isAbsolute, relative } from 'node:path';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { pieceToQuery, prepareQuery, scoreFuzzy2 } from 'vs/base/common/fuzzyScorer.js';
import { URI, uriToFsPath } from 'vs/base/common/uri.js';
import { SymbolKind, SymbolKinds } from 'vs/editor/common/languages.js';
import { getWorkspaceSymbols, WorkspaceSymbolProviderRegistry } from 'vs/workbench/contrib/search/common/search.js';
import { containingFolder } from './workspace.mjs';

const limit = 500;
const label = value => typeof value === 'string' ? value.slice(0, 512).replace(/[\u0000-\u001f]/g, ' ').trim().toWellFormed() : '';
// Quick Open lists these together with files. It leaves out what is in others.
const global = new Set([SymbolKind.Class, SymbolKind.Enum, SymbolKind.File, SymbolKind.Interface, SymbolKind.Namespace, SymbolKind.Package, SymbolKind.Module]);
const position = (line, column) => ({ line: line - 1, character: column - 1 });

export function displaySymbol(symbol, lazy = false) {
  const { uri, range } = symbol.location;
  if (uri?.scheme !== 'file' || typeof uri.path !== 'string' || (!range && !lazy)) return;
  // Resolution may change a path while retaining the original URI's cached fsPath.
  const path = uriToFsPath(uri, false);
  if (path.length > 4096 || !isAbsolute(path) || path.includes('\0') || !path.isWellFormed()) return;
  const name = label(symbol.name);
  if (!name || !Number.isInteger(symbol.kind) || symbol.kind < SymbolKind.File || symbol.kind > SymbolKind.TypeParameter) return;
  // A provider with resolve support can omit the range until acceptance.
  const { startLineNumber: a, startColumn: b, endLineNumber: c, endColumn: d } = range ?? {
    startLineNumber: 1, startColumn: 1, endLineNumber: 1, endColumn: 1,
  };
  if (![a, b, c, d].every(n => Number.isInteger(n) && n > 0 && n <= 0x7fffffff) ||
      a > c || (a === c && b > d)) return;
  return {
    name, container: label(symbol.containerName) || undefined, kind: symbol.kind, path,
    start: position(a, b), end: position(c, d),
  };
}

// Like SymbolsQuickAccessProvider, ask providers for the first term, then
// match the rest against either a multi-word name or its container and path.
function searchTerms(value, place) {
  const query = prepareQuery(value);
  const split = query.values?.length > 1;
  const name = split ? pieceToQuery(query.values[0]) : query;
  const container = split && pieceToQuery(query.values.slice(1));
  const full = { ...query, values: undefined };
  return {
    query: name.original,
    score(item) {
      if (!name.original) return 0;
      if (container) {
        const [exact] = scoreFuzzy2(item.name, full);
        if (exact != null) return exact;
      }
      const [score] = scoreFuzzy2(item.name, name);
      if (score == null || !container) return score;
      const [extra] = scoreFuzzy2(`${item.container ? `${item.container} • ` : ''}${place(item.path)}`, container);
      if (extra != null) return score + extra;
    },
  };
}

export function createWorkspaceSymbols({ ext, activate, send, folders }) {
  const features = ext.ExtHostLanguageFeatures;
  const registrations = new Map();
  let active;

  /** The path as the list shows it. */
  function place(path) {
    const folder = containingFolder(folders, path);
    if (!folder) return path;
    const inside = relative(folder.uri.fsPath, path);
    return folders.length > 1 ? `${folder.name} • ${inside}` : inside;
  }

  // The best first, then by name and kind.
  const order = (a, b) => b.score - a.score || a.item.name.toLowerCase().localeCompare(b.item.name.toLowerCase())
    || SymbolKinds.toIcon(a.item.kind).id.localeCompare(SymbolKinds.toIcon(b.item.kind).id);

  function release(handle, id) {
    if (id != null) features.$releaseWorkspaceSymbols(handle, id).catch(console.warn);
  }

  function cancel() {
    const state = active;
    active = undefined;
    if (!state) return;
    state.source.dispose(true);
    for (const [handle, id] of state.caches) release(handle, id);
  }

  function register(handle, supportsResolve) {
    const provider = {
      handle,
      async provideWorkspaceSymbols(query, token) {
        try {
          const result = await features.$provideWorkspaceSymbols(handle, query, token);
          // API calls may run while the picker is visible. Only its own
          // provider lists need to survive for lazy resolution.
          const current = active && active.source.token === token && registrations.has(handle);
          if (current && supportsResolve && result.cacheId != null) active.caches.set(handle, result.cacheId);
          else release(handle, result.cacheId);
          if (token.isCancellationRequested || !registrations.has(handle)) return [];
          const symbols = token === CancellationToken.None ? result.symbols : result.symbols.slice(0, 5000);
          return symbols.filter(symbol => {
            if (!symbol.location?.uri || typeof symbol.name !== 'string') return false;
            symbol.location.uri = URI.revive(symbol.location.uri);
            return true;
          });
        } catch (error) {
          if (!token.isCancellationRequested) console.warn(error);
          return [];
        }
      },
    };
    if (supportsResolve) {
      provider.resolveWorkspaceSymbol = (symbol, token) => features.$resolveWorkspaceSymbol(handle, symbol, token);
    }
    registrations.set(handle, WorkspaceSymbolProviderRegistry.register(provider));
  }

  async function request({ session, query, global: only }) {
    cancel();
    const state = active = { session, source: new CancellationTokenSource(), caches: new Map(), entries: [] };
    try {
      await activate('onCommand:workbench.action.showAllSymbols');
      if (active !== state) return;
      const terms = searchTerms(query, place);
      const results = await getWorkspaceSymbols(terms.query, state.source.token);
      if (active !== state) return;
      for (const { symbol, provider } of results) {
        if (!registrations.has(provider.handle)) continue;
        const item = displaySymbol(symbol, !!provider.resolveWorkspaceSymbol);
        if (!item || only && item.container && !global.has(item.kind)) continue;
        const score = terms.score(item);
        if (score != null) state.entries.push({ symbol, provider, item, score });
      }
      state.entries.sort(order);
      if (state.entries.length > limit) state.entries.length = limit;
      const retained = new Set(state.entries.map(entry => entry.provider.handle));
      for (const [handle, id] of state.caches) {
        if (retained.has(handle)) continue;
        release(handle, id);
        state.caches.delete(handle);
      }
    } catch (error) {
      if (active !== state) return;
      console.warn(error);
      state.entries = [];
    }
    if (!state.entries.length) cancel();
    send({ type: 'workspaceSymbols', session, items: state.entries.map(entry => entry.item) });
  }

  async function resolve({ session, index }) {
    const state = active;
    const reply = { type: 'workspaceSymbol', session, item: null };
    if (!state || state.session !== session) return send(reply);
    const entry = Number.isInteger(index) && state.entries[index];
    try {
      if (entry && registrations.has(entry.provider.handle)) {
        const { symbol, provider } = entry;
        state.resolving = provider.handle;
        const resolved = await provider.resolveWorkspaceSymbol?.(symbol, state.source.token);
        if (registrations.has(provider.handle)) reply.item = displaySymbol(resolved ?? symbol) ?? null;
      }
    } catch (error) {
      if (active === state) console.warn(error);
    }
    if (active !== state) return;
    cancel();
    send(reply);
  }

  return {
    services: { $registerNavigateTypeSupport: register },
    request, resolve, cancel,
    dismiss({ session }) {
      if (session === active?.session) cancel();
    },
    unregister(handle) {
      if (!registrations.has(handle)) return;
      registrations.get(handle).dispose();
      registrations.delete(handle);
      if (active?.resolving === handle) {
        send({ type: 'workspaceSymbol', session: active.session, item: null });
        cancel();
        return;
      }
      release(handle, active?.caches.get(handle));
      active?.caches.delete(handle);
    },
    async execute(query) {
      // The API command consumes the full DTOs, including non-file URIs.
      return (await getWorkspaceSymbols(query)).map(result => result.symbol);
    },
  };
}
