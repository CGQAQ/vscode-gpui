import {
  CompletionItemKind, DocumentHighlightKind, getCSSLanguageService, getLESSLanguageService, getSCSSLanguageService,
  newCSSDataProvider,
} from 'vscode-css-languageservice';
import { addData, completions, hover } from '../worker.mjs';

const factories = { css: getCSSLanguageService, scss: getSCSSLanguageService, less: getLESSLanguageService };
const services = new Map();
const kinds = Object.fromEntries(Object.entries(CompletionItemKind).map(([key, value]) => [value, key]));

// Only use the package's bundled data and the current buffer. In particular,
// do not provide a filesystem, URL resolver, compiler or @import loader.
function serviceFor(language) {
  if (!services.has(language)) {
    services.set(language, factories[language]({ clientCapabilities: {
      textDocument: {
        hover: { contentFormat: ['markdown'] },
        completion: { completionItem: { documentationFormat: ['plaintext'], snippetSupport: true } },
      },
    } }));
  }
  return services.get(language);
}

function actions(service, doc, parsed, range, settings) {
  const start = doc.offsetAt(range.start);
  const end = doc.offsetAt(range.end);
  const diagnostics = service.doValidation(doc, parsed, settings).filter(d =>
    doc.offsetAt(d.range.start) <= end && doc.offsetAt(d.range.end) >= start).slice(0, 100);
  return service.doCodeActions2(doc, range, { diagnostics }, parsed).slice(0, 100).flatMap(action => {
    const changes = action.edit?.documentChanges;
    if (changes?.length !== 1 || changes[0].textDocument?.uri !== doc.uri ||
        changes[0].textDocument.version !== doc.version) return [];
    return [{ title: action.title, edits: changes[0].edits }];
  });
}

const provider = ({ version = 1, properties = [], atDirectives = [], pseudoClasses = [], pseudoElements = [] }) =>
  newCSSDataProvider({ version, properties, atDirectives, pseudoClasses, pseudoElements });

export function stylesheet(doc, { method, params, settings, customData }) {
  const service = serviceFor(doc.languageId);
  addData(service, customData, provider);
  if (method === 'format') return service.format(doc, params.range, params.options);
  if (method === 'fold') return service.getFoldingRanges(doc, { rangeLimit: 5000 });
  const parsed = service.parseStylesheet(doc);
  const pos = params?.position;
  switch (method) {
    case 'validate': return service.doValidation(doc, parsed, settings).slice(0, 500);
    case 'complete': return completions(service.doComplete(doc, pos, parsed, settings.completion), doc, pos, kinds);
    case 'hover': return hover(service.doHover(doc, pos, parsed, settings.hover));
    case 'selection': return service.getSelectionRanges(doc, params.positions, parsed);
    case 'symbols': return service.findDocumentSymbols2(doc, parsed).slice(0, 5000);
    case 'colors': return service.findDocumentColors(doc, parsed).slice(0, 1000);
    case 'presentations': return service.getColorPresentations(doc, parsed, params.color, params.range);
    case 'definition': {
      const target = service.findDefinition(doc, pos, parsed);
      return target?.uri === doc.uri ? target.range : undefined;
    }
    case 'references': case 'highlights': {
      const items = service.findDocumentHighlights(doc, pos, parsed);
      return items.filter(item => method === 'highlights' || params.includeDeclaration || item.kind !== DocumentHighlightKind.Write)
        .slice(0, 5000);
    }
    case 'prepareRename': return service.prepareRename(doc, pos, parsed);
    case 'rename': return service.doRename(doc, pos, params.newName, parsed).changes?.[doc.uri];
    case 'actions': return actions(service, doc, parsed, params.range, settings);
  }
}
