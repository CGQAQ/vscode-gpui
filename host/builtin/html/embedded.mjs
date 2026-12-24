import { attributeEdits, project, regions } from './regions.mjs';

function mapped(items, map) {
  return items?.map(item => ({ ...item, range: map(item.range) })).filter(item => item.range);
}

async function styles(doc, parts, { method, params = {}, settings }) {
  if (!settings.css || !parts.some(p => p.mode === 'css')) return [];
  const { stylesheet } = await import('../css/service.mjs');
  const { embedded, offset, range } = project(doc, parts.filter(p => p.mode === 'css'), 'css');
  const position = p => embedded.positionAt(offset(p));
  const toPage = r => {
    const start = embedded.offsetAt(r.start);
    return range(start, embedded.offsetAt(r.end) - start, method === 'validate');
  };
  const request = { ...params };
  if (params.position) request.position = position(params.position);
  if (params.range) request.range = { start: position(params.range.start), end: position(params.range.end) };
  if (method === 'selection') request.positions = [request.position];
  const result = await stylesheet(embedded, { method, params: request, settings: settings.css, root: settings.root });
  if (!result) return;
  switch (method) {
    case 'fold': return result.flatMap(item => {
      const target = toPage({
        start: { line: item.startLine, character: 0 }, end: { line: item.endLine, character: 0 },
      });
      return target ? [{ ...item, startLine: target.start.line, endLine: target.end.line }] : [];
    });
    case 'symbols': {
      function convert(items, depth = 0) {
        if (!items || depth > 64) return [];
        return mapped(items, toPage).flatMap(item => {
          const selectionRange = toPage(item.selectionRange);
          return selectionRange ? [{ ...item, selectionRange, children: convert(item.children, depth + 1) }] : [];
        });
      }
      return convert(result);
    }
    case 'validate': return mapped(result, toPage).map(d => ({ ...d, embeddedLanguage: 'css' }));
    case 'highlights': case 'references': case 'colors': return mapped(result, toPage);
    case 'definition': case 'prepareRename': return toPage(result);
    case 'selection': {
      const ranges = [];
      for (let at = result[0]; at; at = at.parent) ranges.push(toPage(at.range));
      return ranges.filter(Boolean);
    }
    case 'hover': {
      const target = result.range && toPage(result.range);
      if (target) return { ...result, range: target };
      return;
    }
    case 'complete': case 'presentations':
      return result.flatMap(item => {
        const target = item.textEdit?.range && toPage(item.textEdit.range);
        return target ? [{ ...item, textEdit: { ...item.textEdit, range: target } }] : [];
      });
    case 'rename': {
      const edits = mapped(result, toPage);
      if (edits.length === result.length) return edits;
      return;
    }
    case 'actions': return result.flatMap(action => {
      const edits = mapped(action.edits, toPage);
      return edits.length === action.edits.length ? [{ ...action, edits }] : [];
    });
  }
}

const isScript = part => part.mode === 'javascript' || part.mode === 'typescript';

/** The parts of a script or a stylesheet around a place, then those of the page. */
export async function selection(service, doc, position, settings) {
  let [outer] = service.getSelectionRanges(doc, [position]);
  const cursor = doc.offsetAt(position), parts = regions(service, doc);
  const current = parts.find(part => part.start <= cursor && cursor <= part.end);
  const job = { method: 'selection', params: { position }, settings };
  let ranges = [];
  if (current?.mode === 'css') ranges = await styles(doc, parts, job);
  else if (current && isScript(current) && settings.scripts) {
    ranges = (await import('./javascript.mjs')).script(doc, parts, current, job) ?? [];
  }
  if (!ranges.length) return outer;
  const size = range => doc.offsetAt(range.end) - doc.offsetAt(range.start);
  const all = [...ranges, { start: doc.positionAt(current.start), end: doc.positionAt(current.end) }];
  while (outer && (size(outer.range) <= current.end - current.start)) outer = outer.parent;
  return all.filter((range, i) => !i || size(range) > size(all[i - 1])).reduceRight((parent, range) => ({ range, parent }), outer);
}

export const markup = Symbol('markup');

// Keep HTML handling for markup, tag closing and whole-page formatting.
// Inside embedded content, an empty provider result must stay empty.
export async function embedded(service, doc, job) {
  const { method, params = {}, settings } = job;
  const pos = params.position ?? params.range?.start;
  const all = ['validate', 'symbols', 'fold'].includes(method);
  if (!pos && !all && method !== 'colors' && method !== 'tokens') return markup;
  const parts = regions(service, doc);
  if (method === 'colors') return styles(doc, parts, job);
  if (method === 'tokens') {
    if (settings.scripts && parts.some(isScript)) return (await import('./javascript.mjs')).script(doc, parts, undefined, job);
    return;
  }
  if (all) {
    const results = [];
    if (settings.css && (method !== 'validate' || settings.css.validate)) results.push(...await styles(doc, parts, job));
    if (settings.scripts && (method !== 'validate' || settings.validateScripts) &&
        parts.some(p => p.end > p.start && isScript(p))) {
      const { script } = await import('./javascript.mjs');
      results.push(...script(doc, parts, undefined, job));
    }
    return results.slice(0, method === 'validate' ? 500 : 5000);
  }
  const cursor = doc.offsetAt(pos);
  const current = parts.find(p => p.start <= cursor && cursor <= p.end);
  if (!current) return markup;
  if (params.range && doc.offsetAt(params.range.end) > current.end) return;
  if (current.mode === 'css' && settings.css && method !== 'signature') {
    return attributeEdits(doc, parts, method, await styles(doc, parts, job));
  }
  if (isScript(current) && settings.scripts &&
      method !== 'actions' && method !== 'presentations') {
    const { script } = await import('./javascript.mjs');
    return attributeEdits(doc, parts, method, script(doc, parts, current, job));
  }
}
