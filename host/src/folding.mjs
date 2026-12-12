import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { MAX_FOLDING_REGIONS } from 'vs/editor/contrib/folding/browser/foldingRanges.js';
import { computeRanges } from 'vs/editor/contrib/folding/browser/indentRangeProvider.js';
import { sanitizeRanges } from 'vs/editor/contrib/folding/browser/syntaxRangeProvider.js';

export function createFolding({ ext, providers, configuration }) {
  const registry = new Map();
  const events = new Map();
  let revision = 0;

  async function query(doc, fresh) {
    const { defaults, userLocal, workspace } = configuration;
    const settings = defaults.merge(userLocal, workspace).override(doc.languageId);
    if (settings.getValue('editor.folding') === false) return [];
    const lines = doc.text.split(/\r\n|\r|\n/);
    const max = settings.getValue('editor.foldingMaximumRegions');
    const limit = Number.isInteger(max) ? Math.min(MAX_FOLDING_REGIONS, Math.max(1, max)) : 5000;
    const limits = { limit, update() {} };
    const uri = URI.file(doc.path);
    let regions;
    if (settings.getValue('editor.foldingStrategy') !== 'indentation') {
      // No permanent cache. A provider change during a query invalidates its
      // result. Retry once so a noisy provider cannot hold the command open.
      for (let attempt = 0; attempt < 2; attempt++) {
        const start = revision;
        const lists = await Promise.all(providers(registry, doc).map(async (handle, rank) => {
          try {
            const ranges = await ext.ExtHostLanguageFeatures.$provideFoldingRanges(handle, uri, {}, CancellationToken.None);
            return ranges?.filter(r => Number.isInteger(r.start) && Number.isInteger(r.end)
              && r.start > 0 && r.end > r.start && r.end <= lines.length).map(r => ({ ...r, rank }));
          } catch (error) {
            console.warn(error);
          }
        }));
        if (!fresh(doc)) return [];
        if (start !== revision) continue;
        // Returning [] suppresses the indentation fallback. Returning null or
        // undefined lets the remaining providers or indentation supply ranges.
        if (lists.some(Array.isArray)) regions = sanitizeRanges(lists.filter(Array.isArray).flat(), limits);
        break;
      }
    }
    if (!regions) {
      const size = settings.getValue('editor.tabSize');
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

  return {
    services: {
      $registerFoldingRangeProvider(handle, selector, _extension, event) {
        registry.set(handle, selector);
        if (event != null) events.set(event, handle);
        revision++;
      },
      $emitFoldingRangeEvent(event) {
        if (events.has(event)) revision++;
      },
    },
    unregister(handle) {
      if (!registry.delete(handle)) return;
      for (const [id, owner] of events) if (owner === handle) events.delete(id);
      revision++;
    },
    query,
  };
}
