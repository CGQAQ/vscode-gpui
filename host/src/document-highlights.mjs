import { isAbsolute } from 'node:path';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { Range } from 'vs/editor/common/core/range.js';
import { score } from 'vs/editor/common/languageSelector.js';
import { DocumentHighlightKind as Kind } from 'vs/editor/common/languages.js';
import { EditPositions } from './text-edits.mjs';
import { isLocalResource } from './webview-uri.mjs';
import { containingFolder } from './workspace.mjs';

const limit = 5000;
const origin = { line: 0, character: 0 };
const same = (a, b) => a.line === b.line && a.character === b.character;

function* unique(items) {
  const seen = new Set();
  for (const item of items) {
    if (!Range.isIRange(item?.range)) continue;
    const { kind = Kind.Text } = item;
    if (kind !== Kind.Text && kind !== Kind.Read && kind !== Kind.Write) continue;
    const { startLineNumber: a, startColumn: b, endLineNumber: c, endColumn: d } = item.range;
    const key = [a, b, c, d].join(':');
    if (seen.has(key)) continue;
    seen.add(key);
    yield item;
  }
}

function display(items, text, budget = limit) {
  if (!budget || !items?.length) return [];
  const positions = new EditPositions(text);
  const ranges = [];
  for (const { range, kind = Kind.Text } of unique(items)) {
    const { startLineNumber: a, startColumn: b, endLineNumber: c, endColumn: d } = range;
    try {
      if (positions.offset(a, b) >= positions.offset(c, d)) continue;
    } catch { continue; } // Reject offsets outside a line or inside a surrogate pair.
    ranges.push({ range, kind });
    if (ranges.length === budget) break;
  }
  // The Code OSS and extension enums start at zero. GPUI uses LSP values.
  return ranges.sort((a, b) => Range.compareRangesUsingStarts(a.range, b.range)).map(({ range, kind }) => ({
    kind: kind + 1,
    start: { line: range.startLineNumber - 1, character: range.startColumn - 1 },
    end: { line: range.endLineNumber - 1, character: range.endColumn - 1 },
  }));
}

// Combine repeated entries per resource before sorting and deduplicating.
// A provider may refer only to the documents it received. Leave the source
// document first in the shared budget so its navigation targets are stable.
function displayMultiple(result, primary, peers) {
  const key = uri => JSON.stringify([uri.authority ?? '', uri.path]);
  const groups = new Map([primary, ...peers].map(doc => [key(doc.uri), []]));
  for (const entry of result) {
    const uri = entry?.uri;
    if (!uri || !isLocalResource(uri) || typeof uri.path !== 'string' || uri.query || uri.fragment ||
        !Array.isArray(entry.highlights)) continue;
    groups.get(key(uri))?.push(entry.highlights);
  }
  let remaining = limit;
  function take(doc) {
    if (!remaining) return [];
    const items = display(groups.get(key(doc.uri)).flat(), doc.text, remaining);
    remaining -= items.length;
    return items;
  }
  const items = take(primary);
  const others = peers.map(doc => ({ path: doc.path, version: doc.version, items: take(doc) }));
  return { items, others };
}

export function createDocumentHighlights({ ext, docs, active, activate, providers, send, configuration }) {
  const registry = new Map();
  const multi = new Map();
  const folders = configuration.folders.map(([uri], index) => ({ uri, index }));
  let pending;

  function settings(doc) {
    const { defaults, userLocal, workspace } = configuration;
    const folder = containingFolder(folders, doc.path);
    const scoped = folder && configuration.folders[folder.index][1];
    return defaults.merge(userLocal, workspace, ...(scoped ? [scoped] : [])).override(doc.languageId);
  }

  // Native supplies the visible local files. Never enumerate hidden models,
  // open additional files or hand the same split document to a provider twice.
  function peers({ path, others }) {
    const result = [];
    if (!Array.isArray(others)) return result;
    const seen = new Set([path]);
    for (const peer of others.slice(0, 64)) {
      if (typeof peer?.path !== 'string' || !isAbsolute(peer.path) || seen.has(peer.path) ||
          !Number.isSafeInteger(peer.version) || peer.version < 0) continue;
      const doc = docs.get(peer.path);
      if (!doc || doc.version !== peer.version) continue;
      const uri = URI.file(peer.path);
      if (!isLocalResource(uri)) continue;
      seen.add(peer.path);
      result.push({ uri, path: doc.path, version: doc.version, text: doc.text, languageId: doc.languageId });
    }
    return result;
  }

  function cancel() {
    const state = pending;
    pending = undefined;
    for (const source of state?.queries.values() ?? []) source.cancel();
  }

  function fresh({ event, text, languageId, anchor, others }) {
    const doc = docs.get(event.path);
    return doc && active() === event.path && doc.version === event.version &&
      doc.languageId === languageId && doc.text === text && same(doc.anchor ?? origin, anchor) &&
      same(doc.activePosition ?? doc.anchor ?? origin, event.position) && others.every(peer => {
        const current = docs.get(peer.path);
        return current && current.version === peer.version && current.text === peer.text &&
          current.languageId === peer.languageId;
      });
  }

  async function provide(entries, handle, state, invoke) {
    if (!entries.has(handle) || (state && pending !== state)) return;
    const source = state && new CancellationTokenSource();
    state?.queries.set(handle, source);
    try {
      const value = await invoke(source?.token ?? CancellationToken.None);
      if (entries.has(handle) && Array.isArray(value) && !source?.token.isCancellationRequested) return value;
    } catch (error) {
      if (!source?.token.isCancellationRequested) console.warn(error);
    } finally {
      source?.dispose();
      state?.queries.delete(handle);
    }
  }

  async function queryMultiple(doc, position, state) {
    const uri = URI.file(doc.path);
    // The multi-file API always takes the first defined result. Each provider
    // sees its own matching subset of peers, which can itself be empty.
    for (const handle of providers(multi, doc)) {
      if (pending !== state) return;
      const selector = multi.get(handle);
      const matches = state.others.filter(peer => score(selector, peer.uri, peer.languageId, true) > 0);
      const value = await provide(multi, handle, state, token =>
        ext.ExtHostLanguageFeatures.$provideMultiDocumentHighlights(
          handle, uri, position, matches.map(peer => peer.uri), token));
      if (value !== undefined) return displayMultiple(value, { uri, text: doc.text }, matches);
    }
  }

  async function query(doc, position, options, state) {
    const uri = URI.file(doc.path);
    const handles = providers(registry, doc);
    const ask = handle => provide(registry, handle, state, token =>
      ext.ExtHostLanguageFeatures.$provideDocumentHighlights(handle, uri, position, token));
    if (options.getValue('editor.occurrencesHighlightFromAllProviders') === true) {
      const results = (await Promise.all(handles.map(ask))).filter(Array.isArray);
      if (!results.length) return;
      return state ? results.flat() : [...unique(results.flat())];
    }
    // An empty array is an authoritative answer. Only fall through when the
    // provider declines, fails or is unregistered while answering.
    for (const handle of handles) {
      const value = await ask(handle);
      if (value !== undefined) return value;
    }
  }

  async function request(event) {
    cancel();
    const { session, path, version, position } = event;
    const doc = docs.get(path);
    const state = pending = {
      event, text: doc?.text, languageId: doc?.languageId, anchor: doc?.anchor ?? origin, queries: new Map(), others: [],
    };
    let response = { items: [] };
    try {
      if (!fresh(state)) return;
      const options = settings(doc);
      const mode = ['off', 'singleFile', 'multiFile'].includes(event.occurrencesHighlight)
        ? event.occurrencesHighlight : options.getValue('editor.occurrencesHighlight');
      if (mode === 'off') return;
      if (mode === 'multiFile') state.others = peers(event);
      await activate('onLanguage:' + doc.languageId);
      if (pending !== state || !fresh(state)) return;
      const at = { lineNumber: position.line + 1, column: position.character + 1 };
      if (state.others.length) {
        const result = await queryMultiple(doc, at, state);
        if (pending !== state || !fresh(state)) return;
        if (result) {
          response = result;
          return;
        }
        // No multi-file answer. Preserve the single-provider fallback.
        state.others = [];
      }
      const result = await query(doc, at, options, state);
      if (pending === state && fresh(state)) response.items = display(result, doc.text);
    } finally {
      if (pending === state) {
        pending = undefined;
        send({ type: 'documentHighlights', session, path, version, position, ...response });
      }
    }
  }

  return {
    services: {
      $registerDocumentHighlightProvider(handle, selector) {
        registry.set(handle, selector);
        send({ type: 'highlightProviders', enabled: true });
      },
      $registerMultiDocumentHighlightProvider(handle, selector) {
        multi.set(handle, selector);
        send({ type: 'highlightProviders', enabled: true });
      },
    },
    unregister(handle) {
      if (!registry.delete(handle) && !multi.delete(handle)) return;
      cancel();
      send({ type: 'highlightProviders', enabled: registry.size + multi.size > 0 });
    },
    request, cancel,
    dismiss({ session }) { if (session === pending?.event.session) cancel(); },
    invalidate() { if (pending && !fresh(pending)) cancel(); },
    refresh() {
      cancel();
      if (registry.size || multi.size) send({ type: 'highlightProviders', enabled: true });
    },
    async execute(resource, position) {
      const uri = URI.revive(resource);
      const doc = uri?.scheme === 'file' && docs.get(uri.fsPath);
      if (!doc) return;
      // Explicit API queries remain single-file, even with occurrences off.
      await activate('onLanguage:' + doc.languageId);
      return query(doc, position, settings(doc));
    },
  };
}
