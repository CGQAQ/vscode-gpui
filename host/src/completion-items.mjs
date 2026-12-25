// Where suggestions come from. Groups of extensions are asked in the order
// in which their selectors fit, and the first group with an answer wins.
// Snippets are always asked. Words of open files are only a last resort.
import { LineTokens } from 'vs/editor/common/tokens/lineTokens.js';
import { CompletionItemInsertTextRule, CompletionItemKind as Kind, CompletionItemTag } from 'vs/editor/common/languages.js';
import { SnippetParser } from 'vs/editor/contrib/snippet/browser/snippetParser.js';
import { SnippetCompletionProvider } from 'vs/workbench/contrib/snippets/browser/snippetCompletionProvider.js';
import { SnippetSource } from 'vs/workbench/contrib/snippets/browser/snippetsFile.js';
import { ISuggestDataDtoField as field, ISuggestResultDtoField as list } from 'vs/workbench/api/common/extHost.protocol.js';
import { rank, resourceOf } from './texts.mjs';

export const SNIPPETS = 'snippetCompletions';
export const WORDS = 'wordbasedCompletions';
// Like a provider for every language.
const wordScore = 5;
const maxWords = 10_000;
const maxTime = 100;
const none = Object.freeze([]);

export const labelOf = item => item.label.label ?? item.label;

// Match MainThreadLanguageFeatures._inflateSuggestDto. The upstream API
// converter needs the original template, both ranges and the command cache
// identity, none of which should be replaced by a native menu preview.
export function inflate(dto, range) {
  const label = dto[field.label];
  const text = label?.label ?? label;
  const id = dto[field.commandId];
  const ident = dto[field.commandIdent];
  const chars = dto[field.commitCharacters];
  return {
    label, kind: dto[field.kind] ?? Kind.Property, tags: dto[field.kindModifier],
    detail: dto[field.detail], documentation: dto[field.documentation],
    sortText: dto[field.sortText] || text, filterText: dto[field.filterText], preselect: dto[field.preselect],
    insertText: dto[field.insertText] ?? text, insertTextRules: dto[field.insertTextRules],
    range: dto[field.range] ?? range, additionalTextEdits: dto[field.additionalTextEdits],
    commitCharacters: chars ? Array.from(chars) : undefined,
    command: id ? { id, title: '', $ident: ident, arguments: ident ? [ident] : dto[field.commandArguments] } : undefined,
  };
}

const settings = {
  showMethods: ['Method'], showFunctions: ['Function'], showConstructors: ['Constructor'], showFields: ['Field'],
  showVariables: ['Variable'], showClasses: ['Class'], showStructs: ['Struct'], showInterfaces: ['Interface'],
  showModules: ['Module'], showProperties: ['Property'], showEvents: ['Event'], showOperators: ['Operator'],
  showUnits: ['Unit'], showValues: ['Value'], showConstants: ['Constant'], showEnums: ['Enum'],
  showEnumMembers: ['EnumMember'], showKeywords: ['Keyword'], showWords: ['Text'], showColors: ['Color', 'Customcolor'],
  showFiles: ['File'], showReferences: ['Reference'], showFolders: ['Folder'], showTypeParameters: ['TypeParameter'],
  showCustomcolors: ['Customcolor'], showSnippets: ['Snippet'], showUsers: ['User'], showIssues: ['Issue'],
};

export const kindSettings = Object.keys(settings);

// The names that `editor.suggest.filteredTypes` has for them.
const others = { showProperties: 'property', showClasses: 'class', showWords: 'text' };
const older = name => others[name] ?? name[4].toLowerCase() + name.slice(5).replace(/s$/, '');

/**
 * The kinds that settings leave out. `own` has what somebody set. The setting
 * with all kinds in one is older, so it only counts where the others say nothing.
 */
export function hiddenKinds(setting, own) {
  const hidden = new Set(), filtered = setting('editor.suggest.filteredTypes') ?? {};
  if (setting('editor.snippetSuggestions') === 'none') hidden.add(Kind.Snippet);
  for (const [name, kinds] of Object.entries(settings)) {
    const shown = own('editor.suggest.' + name) ?? (filtered[older(name)] === false ? false : setting('editor.suggest.' + name));
    if (shown === false) for (const kind of kinds) hidden.add(Kind[kind]);
  }
  return hidden;
}

export function showsDeprecated(setting, own) {
  const name = 'editor.suggest.showDeprecated';
  return own(name) ?? (setting('editor.suggest.filteredTypes')?.deprecated !== false && setting(name) !== false);
}

// The documentation of a snippet is what it inserts.
const template = item => ({
  ...item, documentation: { value: '```\n' + SnippetParser.asInsertText(item.insertText) + '\n```\n' },
});
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;

/** Sorts entries, with snippets first, last or in between. */
export function order(entries, snippets = 'inline') {
  const side = { top: -1, bottom: 1 }[snippets] ?? 0;
  const key = ({ item }) => ({ sort: item.sortText.toLowerCase(), label: labelOf(item) });
  const keys = new Map(entries.map(entry => [entry, key(entry)]));
  return entries.sort((a, b) => {
    const x = keys.get(a), y = keys.get(b);
    return side * (Number(a.item.kind === Kind.Snippet) - Number(b.item.kind === Kind.Snippet)) ||
      compare(x.sort, y.sort) || compare(x.label, y.label) || a.item.kind - b.item.kind;
  });
}

export function lineAt(text, line) {
  let from = 0;
  for (let i = 0; i < line; i++) {
    from = text.indexOf('\n', from) + 1;
    if (!from) return '';
  }
  const end = text.indexOf('\n', from);
  return text.slice(from, end < 0 ? undefined : end).replace(/\r$/, '');
}

export function createSuggestionSources({ features, docs, providers, registry, snippetFiles, lookup, usesInline, setting }) {
  // Code OSS decides by itself which text in front of the cursor belongs to a
  // snippet. It needs a line, its words and the snippets of the language.
  const configurations = {
    getLanguageConfiguration: languageId => ({
      getWordDefinition: () => lookup.pattern(languageId),
      getAutoClosingPairs: () => ({
        autoClosingPairsCloseSingleChar: Map.groupBy(
          lookup.pairs(languageId).filter(([, close]) => close.length === 1).map(([open, close]) => ({ open, close })), pair => pair.close),
      }),
    }),
  };
  const provider = new SnippetCompletionProvider(
    { getLanguageName: languageId => languageId },
    { getSnippets: async (languageId, { path }) => (await snippetFiles(languageId, path)).filter(snippet => snippet.prefix)
      .map(({ id, name, prefix, body, code = body, description, source, kind = SnippetSource.Extension }) => ({
        snippetIdentifier: id, name, prefix, prefixLow: prefix.toLowerCase(), codeSnippet: code, description, source, snippetSource: kind,
      })) },
    configurations,
  );
  async function snippets(doc, position, context, token) {
    const { languageId, path } = doc, line = lineAt(doc.text, position.lineNumber - 1);
    const model = {
      uri: { path }, isDisposed: () => false, getLanguageId: () => languageId, getLanguageIdAtPosition: () => languageId,
      getWordAtPosition: ({ column }) => lookup.word(languageId, line, column),
      tokenization: {
        tokenizeIfCheap() {},
        getLineTokens: () => LineTokens.createEmpty(line, { encodeLanguageId: () => 1, decodeLanguageId: () => languageId }),
      },
    };
    const { suggestions } = await provider.provideCompletionItems(model, position, context, token);
    return suggestions.map(({ label, detail, insertText, range, sortText, kind, insertTextRules, snippet }) =>
      template({ label, detail, insertText, range, sortText, kind, insertTextRules, snippet: snippet.snippetIdentifier }));
  }

  // With tabCompletion set to onlySnippets, Tab inserts the snippet whose
  // whole prefix is in front of the cursor or selected.
  async function prefixed(doc, [anchor, position]) {
    const line = lineAt(doc.text, position.line), from = Math.min(anchor.character, position.character);
    if (anchor.line !== position.line) return none;
    const selected = line.slice(from, Math.max(anchor.character, position.character));
    const typed = selected || line.slice(0, position.character).slice(-100).match(/\S*$/)[0];
    const matching = (await snippetFiles(doc.languageId, doc.path))
      .filter(({ prefix }) => prefix && (selected ? selected === prefix : typed.endsWith(prefix)));
    return matching.map(({ id, name, prefix, body, code = body, description, source }) => ({
      source: SNIPPETS, asked: position.character, incomplete: false,
      item: template({
        snippet: id, label: { label: prefix, description: name }, detail: (description || name) + ' (' + source + ')', insertText: code,
        sortText: prefix, kind: Kind.Snippet, insertTextRules: CompletionItemInsertTextRule.InsertAsSnippet,
        range: { startLineNumber: position.line + 1, startColumn: position.character - (selected ? 0 : prefix.length) + 1,
          endLineNumber: position.line + 1, endColumn: position.character + 1 },
      }),
    }));
  }

  function textual(doc, position) {
    const mode = setting(doc, 'editor.wordBasedSuggestions') ?? 'offWithInlineSuggestions';
    if (mode === 'off' || (mode === 'offWithInlineSuggestions' && usesInline(doc))) return none;
    const models = [doc];
    if (mode !== 'currentDocument') {
      for (const other of docs.values()) {
        if (other.path !== doc.path && (mode === 'allDocuments' || other.languageId === doc.languageId)) models.push(other);
      }
    }
    const pattern = lookup.pattern(doc.languageId), { lineNumber, column } = position;
    const word = lookup.word(doc.languageId, lineAt(doc.text, lineNumber - 1), column);
    const insert = { startLineNumber: lineNumber, startColumn: word?.startColumn ?? column, endLineNumber: lineNumber, endColumn: column };
    const range = { insert, replace: { ...insert, endColumn: word?.endColumn ?? column } };
    const found = new Set(), deadline = performance.now() + maxTime;
    collect: for (const { text } of models) {
      for (const line of text.split(/\r\n|\r|\n/)) {
        // Extensions wait while this reads very large files.
        if (performance.now() > deadline) break collect;
        for (const [match] of line.matchAll(pattern)) {
          if (match === word?.word || !Number.isNaN(Number(match))) continue;
          found.add(match);
          if (found.size > maxWords) break collect;
        }
      }
    }
    return [...found].map(text => ({ label: text, insertText: text, sortText: text, kind: Kind.Text, range }));
  }

  /**
   * Asks for suggestions at a position that counts from one. `only` leaves
   * just some sources. `reuse` has entries of sources that need no question.
   */
  async function gather(doc, position, { context, token, lists, only, reuse = new Map(), hidden = new Set(), deprecated = true }) {
    const uri = resourceOf(doc.path), entries = [];
    const asked = position.column - 1;
    function add(source, items, incomplete, list) {
      let added = false;
      for (const { id, item } of items) {
        if (hidden.has(item.kind) || (!deprecated && item.tags?.includes(CompletionItemTag.Deprecated))) continue;
        entries.push({ source, id, item, asked, incomplete, list });
        added = true;
      }
      return added;
    }
    function again(source) {
      const items = reuse.get(source);
      if (items) entries.push(...items);
      return items;
    }
    const wanted = source => !only?.size || only.has(source);
    async function ask(source) {
      const known = again(source);
      if (known) return known.length > 0;
      if (!wanted(source)) return false;
      if (source === WORDS) return add(WORDS, textual(doc, position).map(item => ({ item })), false);
      let data;
      try {
        data = await features.$provideCompletionItems(source, uri, position, context, token);
      } catch (error) {
        if (!token.isCancellationRequested) console.warn(error);
      }
      if (!data) return false;
      const list_ = typeof data.x === 'number' ? { handle: source, id: data.x } : undefined;
      if (list_) lists.push(list_);
      const items = data[list.completions].filter(dto => typeof (dto[field.label]?.label ?? dto[field.label]) === 'string')
        .map(dto => ({ id: dto.x, item: inflate(dto, data[list.defaultRanges]) }));
      return add(source, items, !!data[list.isIncomplete], list_);
    }
    async function askSnippets() {
      if (hidden.has(Kind.Snippet) || again(SNIPPETS) || !wanted(SNIPPETS)) return;
      add(SNIPPETS, (await snippets(doc, position, context, token)).map(item => ({ item })), false);
    }
    const templates = askSnippets();
    const handles = providers(registry, doc);
    const groups = Map.groupBy(handles, handle => rank(registry.get(handle), doc));
    if (!handles.some(handle => registry.get(handle).every(filter => filter.exclusive))) {
      groups.set(wordScore, [...groups.get(wordScore) ?? [], WORDS]);
    }
    for (const [, group] of [...groups].sort(([a], [b]) => b - a)) {
      const answers = await Promise.all(group.map(ask));
      if (answers.includes(true) || token.isCancellationRequested) break;
    }
    await templates;
    return entries;
  }
  return { gather, prefixed };
}
