import {
  CompletionItemKind, DocumentHighlightKind, getCSSLanguageService, getLESSLanguageService, getSCSSLanguageService,
  newCSSDataProvider,
} from 'vscode-css-languageservice';
import { addData, completions, hover } from '../worker.mjs';
import { contextOf, files } from './files.mjs';

const factories = { css: getCSSLanguageService, scss: getSCSSLanguageService, less: getLESSLanguageService };
const services = new Map();
const kinds = Object.fromEntries(Object.entries(CompletionItemKind).map(([key, value]) => [value, key]));

// Only use the package's bundled data, the current buffer and the names of
// files. There is no compiler here, and nothing loads an @import.
function serviceFor(language, host) {
  const key = language + ' ' + host;
  if (!services.has(key)) {
    services.set(key, factories[language]({ fileSystemProvider: files(host), clientCapabilities: {
      textDocument: {
        hover: { contentFormat: ['markdown'] },
        completion: { completionItem: { documentationFormat: ['plaintext'], snippetSupport: true } },
      },
    } }));
  }
  return services.get(key);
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

export async function stylesheet(doc, { method, params, settings, customData, folders = [] }) {
  const service = serviceFor(doc.languageId, URL.parse(doc.uri)?.host ?? '');
  addData(service, customData, provider);
  if (method === 'format') return service.format(doc, params.range, params.options);
  if (method === 'fold') return service.getFoldingRanges(doc, { rangeLimit: 5000 });
  const parsed = service.parseStylesheet(doc);
  const pos = params?.position;
  switch (method) {
    case 'validate': return service.doValidation(doc, parsed, settings).slice(0, 500);
    case 'complete': {
      const list = await service.doComplete2(doc, pos, parsed, contextOf(doc.uri, folders), settings.completion);
      return completions(list, doc, pos, kinds);
    }
    case 'links': return service.findDocumentLinks2(doc, parsed, contextOf(doc.uri, folders));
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
