import ts from 'typescript';
import { SymbolKind } from 'vscode-html-languageservice';
import { dirname, join, resolve } from 'node:path';
import { project } from './regions.mjs';

// An in-memory compiler host for one HTML page at a time. The only disk files
// visible to TypeScript are bundled declaration libraries. Never expose the
// real workspace path, tsconfig, imports, type roots, plugins or a local SDK.
const lib = dirname(ts.getDefaultLibFilePath({}));
const defaultLib = ts.getDefaultLibFileName({ target: ts.ScriptTarget.ES2022 });
const jquery = 'jquery.d.ts';
const allowedLibs = new Set([defaultLib, jquery, ...ts.libMap.values()]);
const libraries = new Map();
let files = new Map(), revision = 0;
function library(file) {
  if (!file.startsWith('/lib/') || !allowedLibs.has(file.slice(5))) return;
  // Many pages use jQuery without a word about it, so VS Code knows it too.
  const folder = file === '/lib/' + jquery ? resolve(import.meta.dirname, '../../dist/typescript') : lib;
  if (!libraries.has(file)) libraries.set(file, ts.sys.readFile(join(folder, file.slice(5))));
  return libraries.get(file);
}
const options = {
  target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Classic,
  allowJs: true, noEmit: true, skipLibCheck: true, types: [], plugins: [],
};
const readFile = file => files.get(file)?.text ?? library(file);
const service = ts.createLanguageService({
  getCompilationSettings: () => options,
  getProjectVersion: () => String(revision),
  getCurrentDirectory: () => '/html',
  getDefaultLibFileName: () => '/lib/' + defaultLib,
  getScriptFileNames: () => [...files.keys(), '/lib/' + jquery].filter(file => readFile(file) !== undefined),
  getScriptVersion: file => files.has(file) ? String(revision) : '0',
  getScriptSnapshot(file) {
    const text = readFile(file);
    if (text !== undefined) return ts.ScriptSnapshot.fromString(text);
  },
  readFile,
  fileExists: file => readFile(file) !== undefined,
  directoryExists: path => path === '/lib' || path === '/html',
  resolveModuleNameLiterals: names => names.map(() => ({ resolvedModule: undefined })),
});

function update(doc, parts) {
  const groups = new Map();
  let modules = 0;
  for (const part of parts) {
    if (part.mode !== 'javascript' && part.mode !== 'typescript') continue;
    if (part.module && ++modules > 64) continue;
    const name = part.module ? 'module-' + modules : 'page';
    const file = '/html/' + name + (part.mode === 'typescript' ? '.ts' : '.js');
    if (!groups.has(file)) groups.set(file, []);
    groups.get(file).push(part);
    part.file = file;
  }
  const next = new Map();
  for (const [file, regions] of groups) next.set(file, project(doc, regions, regions[0].mode));
  if (next.size !== files.size || [...next].some(([name, data]) => files.get(name)?.text !== data.text)) revision++;
  files = next;
}

const display = parts => ts.displayPartsToString(parts);
const kinds = {
  'class': 'Class', 'local class': 'Class', interface: 'Interface', type: 'TypeParameter', function: 'Function',
  'local function': 'Function', method: 'Method', constructor: 'Constructor', keyword: 'Keyword', property: 'Property',
  getter: 'Property', setter: 'Property', const: 'Constant', enum: 'Enum', 'enum member': 'EnumMember', module: 'Module',
};
const range = (file, span) => files.get(file)?.range(span.start, span.length);

function validate() {
  const issues = [];
  for (const file of files.keys()) {
    const errors = service.getSyntacticDiagnostics(file).concat(service.getSemanticDiagnostics(file));
    for (const d of errors) {
      // Imports have no filesystem resolver. Report errors in the page only.
      if (d.start === undefined || d.code === 2792 || d.code === 2307) continue;
      const target = files.get(file).range(d.start, d.length, true);
      if (!target) continue;
      issues.push({
        range: target, code: d.code, embeddedLanguage: files.get(file).embedded.languageId,
        severity: d.category === ts.DiagnosticCategory.Error ? 1 : 2,
        message: ts.flattenDiagnosticMessageText(d.messageText, '\n'),
      });
      if (issues.length >= 500) return issues;
    }
  }
  return issues;
}

const tag = ({ name, text }) => {
  const words = display(text);
  // The name of a parameter comes first.
  const [, param, rest] = /^(?:param|template|augments|extends)$/.test(name) && /^(\S+)\s*-?\s*(.*)$/s.exec(words) || [];
  const about = param ? rest : words;
  return `*@${name}*` + (param ? ` \`${param}\`` : '') + (about && (/\n/.test(about) ? '  \n' : ' — ') + about);
};

/** The colors that only TypeScript knows, in the order of the page. */
function tokens() {
  const items = [];
  for (const [file, { text }] of files) {
    const { spans } = service.getEncodedSemanticClassifications(file, { start: 0, length: text.length }, '2020');
    for (let i = 0; i < spans.length; i += 3) {
      const type = (spans[i + 2] >> 8) - 1;
      const target = type >= 0 && range(file, { start: spans[i], length: spans[i + 1] });
      if (target) items.push({ ...target.start, length: spans[i + 1], type, modifiers: spans[i + 2] & 255 });
    }
  }
  items.sort((a, b) => a.line - b.line || a.character - b.character);
  let line = 0, character = 0;
  return items.flatMap(item => {
    const row = [item.line - line, item.line === line ? item.character - character : item.character,
      item.length, item.type, item.modifiers];
    ({ line, character } = item);
    return row;
  });
}

/** From the smallest part of the script around a place to the largest. */
function selection(file, index) {
  const result = [];
  for (let at = service.getSmartSelectionRange(file, index); at; at = at.parent) result.push(range(file, at.textSpan));
  return result.filter(Boolean);
}

/**
 * Formats a part of one script of a page. `text` is the page with spaces in
 * place of everything else, so its places stay the same.
 */
export function format(text, start, end, indent, { tabSize, insertSpaces, scripts }, mode) {
  const file = '/html/format' + (mode === 'typescript' ? '.ts' : '.js');
  files = new Map([[file, { text }]]);
  revision++;
  const usual = key => scripts[key] !== false, asked = key => scripts[key] === true;
  return service.getFormattingEditsForRange(file, start, end, {
    convertTabsToSpaces: insertSpaces, tabSize, indentSize: tabSize, indentStyle: ts.IndentStyle.Smart,
    newLineCharacter: '\n', baseIndentSize: tabSize * indent,
    ...Object.fromEntries(['insertSpaceAfterCommaDelimiter', 'insertSpaceAfterSemicolonInForStatements',
      'insertSpaceBeforeAndAfterBinaryOperators', 'insertSpaceAfterKeywordsInControlFlowStatements',
      'insertSpaceAfterFunctionKeywordForAnonymousFunctions', 'insertSpaceAfterOpeningAndBeforeClosingEmptyBraces',
    ].map(key => [key, usual(key)])),
    ...Object.fromEntries(['insertSpaceAfterConstructor', 'insertSpaceBeforeFunctionParenthesis',
      'insertSpaceAfterOpeningAndBeforeClosingNonemptyParenthesis', 'insertSpaceAfterOpeningAndBeforeClosingNonemptyBrackets',
      'insertSpaceAfterOpeningAndBeforeClosingNonemptyBraces', 'insertSpaceAfterOpeningAndBeforeClosingTemplateStringBraces',
      'insertSpaceAfterOpeningAndBeforeClosingJsxExpressionBraces', 'insertSpaceAfterTypeAssertion',
      'placeOpenBraceOnNewLineForFunctions', 'placeOpenBraceOnNewLineForControlBlocks',
    ].map(key => [key, asked(key)])),
    semicolons: scripts.semicolons,
  }).filter(({ span }) => span.start >= start && span.start + span.length <= end);
}

function complete(file, index) {
  const info = service.getCompletionsAtPosition(file, index, { includeCompletionsForModuleExports: false });
  if (!info) return;
  const text = files.get(file).text;
  let start = index, end = index;
  while (start > 0 && ts.isIdentifierPart(text.charCodeAt(start - 1), options.target)) start--;
  while (end < text.length && ts.isIdentifierPart(text.charCodeAt(end), options.target)) end++;
  const prefix = text.slice(start, index).toLowerCase();
  const matching = [], others = [];
  for (const entry of info.entries.slice(0, 3000)) {
    if (entry.hasAction || entry.source) continue;
    const span = entry.replacementSpan ?? info.optionalReplacementSpan ?? { start, length: end - start };
    const target = range(file, span);
    if (!target || target.start.line !== target.end.line) continue;
    const group = entry.name.toLowerCase().startsWith(prefix) ? matching : others;
    group.push({
      label: entry.name, kind: kinds[entry.kind] ?? 'Variable', sortText: entry.sortText + entry.name,
      textEdit: { range: target, newText: entry.insertText ?? entry.name },
    });
  }
  return matching.concat(others);
}

function signature(item) {
  let label = display(item.prefixDisplayParts);
  const parameters = item.parameters.map((p, index) => {
    if (index) label += display(item.separatorDisplayParts);
    const start = label.length;
    label += display(p.displayParts);
    return { label: [start, label.length], documentation: display(p.documentation) };
  });
  return { label: label + display(item.suffixDisplayParts), documentation: display(item.documentation), parameters };
}

function outline(method) {
  const items = [];
  let count = 0;
  function symbols(file, entries, depth = 0) {
    if (!entries || depth > 64) return [];
    const result = [];
    for (const item of entries) {
      if (++count > 5000) break;
      const body = range(file, item.spans[0]);
      const selection = item.nameSpan && range(file, item.nameSpan);
      if (!body || !selection) continue;
      result.push({
        name: item.text, kind: SymbolKind[kinds[item.kind]] ?? SymbolKind.Variable,
        range: body, selectionRange: selection, children: symbols(file, item.childItems, depth + 1),
      });
    }
    return result;
  }
  for (const file of files.keys()) {
    if (method === 'symbols') {
      items.push(...symbols(file, service.getNavigationTree(file).childItems));
      continue;
    }
    for (const { textSpan, kind } of service.getOutliningSpans(file)) {
      const target = range(file, textSpan);
      if (!target) continue;
      // A line with a closing bracket stays in sight, the end of a region or a comment does not.
      const last = files.get(file).text[textSpan.start + textSpan.length - 1];
      const endLine = target.end.line - Number('}])`>'.includes(last));
      if (endLine <= target.start.line) continue;
      items.push({ startLine: target.start.line, endLine, kind });
      if (items.length === 5000) return items;
    }
  }
  return items;
}

export function script(doc, parts, current, { method, params }) {
  update(doc, parts);
  if (method === 'validate') return validate();
  if (method === 'tokens') return tokens();
  if (method === 'symbols' || method === 'fold') return outline(method);
  const file = current.file;
  const index = files.get(file)?.offset(params.position);
  if (index === undefined) return;
  switch (method) {
    case 'complete': return complete(file, index);
    case 'selection': return selection(file, index);
    case 'hover': {
      const info = service.getQuickInfoAtPosition(file, index);
      const target = info && range(file, info.textSpan);
      if (!target) return;
      const contents = [{ language: 'typescript', value: display(info.displayParts) }];
      if (info.documentation?.length) contents.push(display(info.documentation));
      if (info.tags?.length) contents.push(info.tags.map(tag).join('  \n\n'));
      return { range: target, contents };
    }
    case 'signature': {
      const help = service.getSignatureHelpItems(file, index, undefined);
      if (help) return {
        activeSignature: help.selectedItemIndex, activeParameter: help.argumentIndex,
        signatures: help.items.slice(0, 100).map(signature),
      };
      return;
    }
    case 'definition': {
      for (const entry of service.getDefinitionAtPosition(file, index) ?? []) {
        const target = range(entry.fileName, entry.textSpan);
        if (target) return target;
      }
      return;
    }
    case 'references': case 'highlights': {
      const groups = service.findReferences(file, index) ?? [];
      return groups.flatMap(group => group.references)
        .filter(r => method === 'highlights' || params.includeDeclaration || !r.isDefinition)
        .map(r => ({ range: range(r.fileName, r.textSpan), kind: r.isWriteAccess ? 3 : 2 }))
        .filter(r => r.range).slice(0, 5000);
    }
    case 'prepareRename': {
      const info = service.getRenameInfo(file, index, { allowRenameOfImportPath: false });
      if (info.canRename) return range(file, info.triggerSpan);
      return;
    }
    case 'rename': {
      if (!ts.isIdentifierText(params.newName, options.target)) return;
      // It would also change the text of a string.
      if (!service.getRenameInfo(file, index, { allowRenameOfImportPath: false }).canRename) return;
      const refs = service.findRenameLocations(file, index, false, false, { providePrefixAndSuffixTextForRename: true });
      const edits = refs?.map(r => ({
        range: range(r.fileName, r.textSpan), newText: (r.prefixText ?? '') + params.newName + (r.suffixText ?? ''),
      }));
      if (edits?.every(e => e.range)) return edits;
    }
  }
}
