import { CompletionItemKind, getLanguageService, newHTMLDataProvider } from 'vscode-html-languageservice';
import { embedded, markup } from './embedded.mjs';
import { addData, completions, hover, serve } from '../worker.mjs';

const kinds = Object.fromEntries(Object.entries(CompletionItemKind).map(([key, value]) => [value, key]));
const service = getLanguageService({ clientCapabilities: {
  textDocument: {
    hover: { contentFormat: ['markdown'] },
    completion: { completionItem: { documentationFormat: ['plaintext'], snippetSupport: true } },
  },
} });

// Resolve links syntactically. No URL requests, file reads, scripts or
// resource loading. Opening a link uses the workbench's normal checks.
function links(doc, root) {
  return service.findDocumentLinks(doc, {
    resolveReference(value, base) {
      try {
        if (root && value.startsWith('/') && base.startsWith('file:')) {
          return new URL(value.slice(1), root.endsWith('/') ? root : root + '/').href;
        }
        return new URL(value, base).href;
      } catch { return undefined; }
    },
  }).filter(item => /^(https|file):/.test(item.target) || item.target.startsWith(doc.uri + '#')).slice(0, 5000);
}

function definition(doc, parsed, pos, root) {
  const match = service.findMatchingTagPosition(doc, pos, parsed);
  if (match) {
    const offset = doc.offsetAt(match);
    return service.findLinkedEditingRanges(doc, pos, parsed)?.find(r =>
      doc.offsetAt(r.start) <= offset && offset <= doc.offsetAt(r.end));
  }
  // The service resolves same-page #id fragments to one-based line,column.
  const offset = doc.offsetAt(pos);
  for (const { range, target } of links(doc, root)) {
    if (!target.startsWith(doc.uri + '#') || doc.offsetAt(range.start) > offset || offset > doc.offsetAt(range.end)) continue;
    const fragment = /^(\d+),(\d+)$/.exec(target.slice(doc.uri.length + 1));
    if (!fragment) continue;
    const start = { line: Number(fragment[1]) - 1, character: Number(fragment[2]) - 1 };
    return { start, end: start };
  }
}

function autoInsert(doc, parsed, pos, ch, options) {
  const offset = doc.offsetAt(pos);
  const source = doc.getText();
  if (!offset || source[offset - 1] !== ch || (ch === '/' && source[offset - 2] !== '<')) return;
  if (ch === '=') {
    const quote = service.doQuoteComplete(doc, pos, parsed, options);
    if (quote) return { text: quote.replace('$1', ''), advance: 1 };
  } else {
    const tag = service.doTagComplete(doc, pos, parsed);
    // Only the initial $0 is a cursor marker. Never interpret a name from
    // the document as a snippet or expand a variable in it.
    if (tag) return ch === '>' ? { text: tag.slice(2), advance: 0 } : { text: tag, advance: tag.length };
  }
}

// Keep functions and selectors under their owning tags in the Outline.
function symbols(doc, parsed, children) {
  const roots = service.findDocumentSymbols2(doc, parsed).slice(0, 5000);
  const elements = new Map();
  function visit(nodes, depth = 0) {
    if (!nodes || depth > 64) return;
    for (const node of nodes) {
      elements.set(doc.offsetAt(node.range.start), node);
      visit(node.children, depth + 1);
    }
  }
  if (children.length) visit(roots);
  for (const child of children) {
    const owner = parsed.findNodeAt(doc.offsetAt(child.selectionRange.start));
    const symbol = elements.get(owner.start);
    if (symbol && doc.offsetAt(child.range.end) <= owner.end) (symbol.children ??= []).push(child);
  }
  return roots;
}

const provider = ({ version = 1, tags = [], globalAttributes = [], valueSets = [] }, i) =>
  newHTMLDataProvider('custom' + i, { version, tags, globalAttributes, valueSets });

serve(async (doc, job) => {
  const { method, params, settings } = job;
  addData(service, job.customData, provider);
  if (method === 'format') return service.format(doc, params.range, params.options);
  if (method === 'selection') return service.getSelectionRanges(doc, params.positions);
  if (method === 'fold') {
    const tags = service.getFoldingRanges(doc, { rangeLimit: 5000 });
    const inner = await embedded(service, doc, job);
    return tags.concat(inner).sort((a, b) => a.startLine - b.startLine).slice(0, 5000);
  }
  if (method === 'symbols') return symbols(doc, service.parseHTMLDocument(doc), await embedded(service, doc, job));
  if (method === 'links') return links(doc, settings.root);
  if (method !== 'autoInsert' && method !== 'linked') {
    const result = await embedded(service, doc, job);
    if (result !== markup) return result;
  }
  const parsed = service.parseHTMLDocument(doc);
  const pos = params.position;
  switch (method) {
    case 'autoInsert': return autoInsert(doc, parsed, pos, params.character, settings.completion);
    case 'complete': return completions(service.doComplete(doc, pos, parsed, settings.completion), doc, pos, kinds);
    case 'hover': return hover(service.doHover(doc, pos, parsed, settings.hover));
    case 'linked': return service.findLinkedEditingRanges(doc, pos, parsed);
    case 'highlights': return service.findDocumentHighlights(doc, pos, parsed);
    case 'references': return service.findDocumentHighlights(doc, pos, parsed).slice(params.includeDeclaration ? 0 : 1);
    case 'prepareRename': {
      const offset = doc.offsetAt(pos);
      return service.findDocumentHighlights(doc, pos, parsed).find(({ range }) =>
        doc.offsetAt(range.start) <= offset && offset <= doc.offsetAt(range.end))?.range;
    }
    case 'definition': return definition(doc, parsed, pos, settings.root);
    case 'rename': return service.doRename(doc, pos, params.newName, parsed)?.changes?.[doc.uri];
  }
});
