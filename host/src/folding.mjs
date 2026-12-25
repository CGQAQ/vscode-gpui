import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { MAX_FOLDING_REGIONS } from 'vs/editor/contrib/folding/browser/foldingRanges.js';
import { computeRanges } from 'vs/editor/contrib/folding/browser/indentRangeProvider.js';
import { sanitizeRanges } from 'vs/editor/contrib/folding/browser/syntaxRangeProvider.js';
import { documentSettings } from './settings.mjs';
import { resourceOf } from './texts.mjs';

export const foldingCommands = [
  'editor.fold', 'editor.unfold', 'editor.toggleFold',
  'editor.foldRecursively', 'editor.unfoldRecursively', 'editor.toggleFoldRecursively',
  'editor.foldAll', 'editor.unfoldAll', 'editor.foldAllExcept', 'editor.unfoldAllExcept',
  'editor.foldAllBlockComments', 'editor.foldAllMarkerRegions', 'editor.unfoldAllMarkerRegions',
  'editor.toggleImportFold', 'editor.createFoldingRangeFromSelection', 'editor.removeManualFoldingRanges',
  'editor.gotoParentFold', 'editor.gotoPreviousFold', 'editor.gotoNextFold', ...Array.from({ length: 7 }, (_, i) => 'editor.foldLevel' + (i + 1)),
];

const isNumber = value => typeof value === 'number' && !Number.isNaN(value);

/** What `editor.fold` and `editor.unfold` can be told. */
export function foldingArguments(id, args) {
  if (args === undefined || args === null || id !== 'editor.fold' && id !== 'editor.unfold') return undefined;
  const { levels, direction, selectionLines } = args;
  const fits = typeof args === 'object' && !Array.isArray(args)
    && (levels === undefined || isNumber(levels)) && (direction === undefined || typeof direction === 'string')
    && (selectionLines === undefined || Array.isArray(selectionLines) && selectionLines.every(isNumber));
  if (!fits) throw Error('argument does not match one of these constraints: arg instanceof constraint, arg.constructor === constraint, nor constraint(arg) === true');
  return { levels, direction, selectionLines: selectionLines?.filter(line => Number.isInteger(line) && line >= 0) };
}

export function createFolding({ ext, providers, configuration, docs, activate, send }) {
  const registry = new Map();
  const events = new Map();
  const owners = new Map();
  let revision = 0;

  const pending = new Map();

  function fresh(doc) {
    const current = docs.get(doc.path);
    return current?.version === doc.version && current.text === doc.text && current.languageId === doc.languageId;
  }

  function dismiss({ session }) {
    pending.get(session)?.source.dispose(true);
    pending.delete(session);
  }

  // All of them, or only those of the extension that the user has chosen.
  function matching(doc) {
    const chosen = documentSettings(configuration, doc).getValue('editor.defaultFoldingRangeProvider');
    const all = providers(registry, doc);
    if (typeof chosen !== 'string' || !chosen) return all;
    return all.filter(handle => owners.get(handle) === chosen.toLowerCase());
  }

  function refresh() {
    revision++;
    send({ type: 'refreshFolding', enabled: !!registry.size });
  }

  async function query(doc, token, native = false) {
    await Promise.all([activate('onLanguage:' + doc.languageId), activate('onLanguage')]);
    if (!fresh(doc) || token.isCancellationRequested) return [];
    // GPUI already has a local highlighter. An unmatched selector must not
    // replace its syntax folds with an unrelated provider's fallback.
    if (native && !matching(doc).length) return null;
    const settings = documentSettings(configuration, doc);
    // The window has asked already, and cells have their own settings.
    if (!native && settings.getValue('editor.folding') === false) return [];
    const lines = doc.text.split(/\r\n|\r|\n/);
    const max = settings.getValue('editor.foldingMaximumRegions');
    const limit = Number.isInteger(max) ? Math.min(MAX_FOLDING_REGIONS, Math.max(1, max)) : 5000;
    const limits = { limit, update() {} };
    const uri = resourceOf(doc.path);
    let regions;
    if (settings.getValue('editor.foldingStrategy') !== 'indentation') {
      // No permanent cache. A provider change during a query invalidates its
      // result. Retry once so a noisy provider cannot hold the command open.
      for (let attempt = 0; attempt < 2; attempt++) {
        const start = revision;
        const lists = await Promise.all(matching(doc).map(async (handle, rank) => {
          try {
            const ranges = await ext.ExtHostLanguageFeatures.$provideFoldingRanges(handle, uri, {}, token);
            return ranges?.filter(r => Number.isInteger(r.start) && Number.isInteger(r.end)
              && r.start > 0 && r.end > r.start && r.end <= lines.length).map(r => ({ ...r, rank }));
          } catch (error) {
            if (!token.isCancellationRequested) console.warn(error);
          }
        }));
        if (token.isCancellationRequested || !fresh(doc)) return [];
        if (start !== revision) continue;
        // Returning [] suppresses the indentation fallback. Returning null or
        // undefined lets the remaining providers or indentation supply ranges.
        if (lists.some(Array.isArray)) regions = sanitizeRanges(lists.filter(Array.isArray).flat(), limits);
        break;
      }
    }
    if (!regions) {
      const size = doc.indentation?.tabSize ?? settings.getValue('editor.tabSize');
      const tabSize = Number.isInteger(size) && size > 0 ? size : 4;
      regions = computeRanges({
        getLineCount: () => lines.length,
        getLineContent: line => lines[line - 1],
        getOptions: () => ({ tabSize }),
      }, doc.languageId === 'python', undefined, limits);
    }
    return Array.from({ length: regions.length }, (_, i) => {
      const type = regions.getType(i);
      return {
        start: regions.getStartLineNumber(i), end: regions.getEndLineNumber(i),
        kind: type ? { value: type } : undefined,
      };
    });
  }

  async function request({ path, session, version }) {
    const doc = docs.get(path);
    if (!doc || doc.version !== version) return;
    const source = new CancellationTokenSource();
    pending.set(session, { source, doc });
    try {
      const ranges = await query(doc, source.token, true);
      if (!pending.has(session) || !fresh(doc)) return;
      // The public API uses inclusive one-based lines. GPUI keeps its
      // terminal line visible, so the one-based end is already exclusive.
      const items = ranges?.map(r => ({ start: r.start - 1, end: r.end, kind: r.kind?.value })) ?? null;
      send({ type: 'foldingRanges', path, session, version, items });
    } finally {
      pending.delete(session);
      source.dispose();
    }
  }

  return {
    request, dismiss, refresh,
    cancel() { for (const session of pending.keys()) dismiss({ session }); },
    invalidate() {
      for (const [session, state] of pending) if (!fresh(state.doc)) dismiss({ session });
    },
    async execute(resource) {
      const doc = docs.at(resource);
      return doc ? query(doc, CancellationToken.None) : [];
    },
    services: {
      $registerFoldingRangeProvider(handle, selector, extension, event) {
        registry.set(handle, selector);
        owners.set(handle, String(extension?.value ?? extension).toLowerCase());
        if (event != null) events.set(event, handle);
        refresh();
      },
      $emitFoldingRangeEvent(event) {
        if (!events.has(event)) return;
        // Active queries already retry on revision changes. Asking the
        // workbench to restart them here could create a refresh loop.
        if (pending.size) revision++;
        else refresh();
      },
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      owners.delete(handle);
      for (const [id, owner] of events) if (owner === handle) events.delete(id);
      refresh();
    },
  };
}
