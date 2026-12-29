// How typed text finds names, and which lines of a file belong together.
exports.modules = {
  filters: 'base/common/filters.ts', files: 'base/common/fuzzyScorer.ts', strings: 'base/common/strings.ts',
  folds: 'editor/contrib/folding/browser/indentRangeProvider.ts', headers: 'editor/common/services/findSectionHeaders.ts',
  nests: 'workbench/contrib/files/common/explorerFileNestingTrie.ts', order: 'base/common/comparers.ts',
  inFile: 'editor/contrib/quickAccess/browser/gotoSymbolQuickAccess.ts', inFolder: 'workbench/contrib/search/browser/symbolsQuickAccess.ts',
  providers: 'workbench/contrib/search/common/search.ts', uri: 'base/common/uri.ts', icons: 'base/common/iconLabels.ts',
};
const slash = process.platform === 'win32' ? '\\' : '/';
const spans = marks => marks && marks.filter(mark => mark.end > mark.start).map(mark => [mark.start, mark.end]);

/** A suggestion: its score and the letters that match. */
function letters({ filters }, typed, word, weak, graceful) {
  const score = filters[graceful ? 'fuzzyScoreGracefulAggressive' : 'fuzzyScore'](typed, typed.toLowerCase(), 0, word, word.toLowerCase(), 0, { firstMatchCanBeWeak: weak, boostFullMatch: true });
  return [typed, word, weak, graceful, score ? [score[0], score.slice(2).reverse()] : null];
}

const words = ({ filters }, typed, text) => [typed, text, spans(filters.or(filters.matchesBaseContiguousSubString, filters.matchesWords)(typed, text))];
const text = ({ filters }, typed, text) => [typed, text, spans(filters.matchesFuzzy(typed, text)), spans(filters.matchesFuzzy(typed, text, true))];

/** Files that Quick Open finds, the best first, with the places in name and folder. */
function files({ files: scorer }, typed, paths) {
  const query = scorer.prepareQuery(typed), cache = {};
  const items = paths.map(path => { const at = path.lastIndexOf(slash); return { label: path.slice(at + 1), description: at < 0 ? '' : path.slice(0, at), path }; });
  const accessor = { getItemLabel: item => item.label, getItemDescription: item => item.description, getItemPath: item => item.path };
  const score = item => scorer.scoreItemFuzzy(item, query, true, accessor, cache);
  const found = items.filter(item => score(item).score > 0).sort((a, b) => scorer.compareItemsByFuzzyScore(a, b, query, true, accessor, cache));
  return [typed, paths, found.map(item => [item.path, spans(score(item).labelMatch ?? []), spans(score(item).descriptionMatch ?? [])])];
}

/** Rows of a list, the best first. Those that only fit by what is behind the name are last. */
function picks({ filters, order }, typed, rows) {
  const name = row => filters.matchesFuzzy(typed, row[0]), found = rows.map((row, at) => [...row, at]).filter(row => name(row) || filters.matchesFuzzy(typed, row[1]));
  return [typed, rows, found.sort((a, b) => !!name(b) - !!name(a) || (name(a) ? order.compareAnything(a[0], b[0], typed.toLowerCase()) : 0)).map(row => row[2])];
}

const token = { isCancellationRequested: false };

/** Symbols of a file: [index, places in the name, places in what it is in] and the names of groups. */
async function inFile(code, typed, symbols) {
  const { AbstractGotoSymbolQuickAccessProvider: Access } = code.inFile, own = Object.create(Access.prototype);
  own.options = undefined;
  const all = symbols.map(([name, kind, containerName]) => ({ name, kind, containerName, range: {}, selectionRange: { startLineNumber: 1, startColumn: 1 } }));
  const found = await own.doGetSymbolPicks(Promise.resolve(all), code.files.prepareQuery(typed.trim()), undefined, token, { uri: '' });
  const rows = found.map(row => {
    if (row.type === 'separator') return row.label;
    const icon = row.label.length - row.symbolName.length, front = symbols[row.index][0].length - symbols[row.index][0].trimStart().length;
    return [row.index, spans(row.highlights.label ?? []).map(span => span.map(at => at - icon + front)), spans(row.highlights.description ?? [])];
  });
  return [typed, symbols, rows];
}

/** Symbols of a folder. */
async function inFolder(code, typed, symbols) {
  const { SymbolsQuickAccessProvider: Access } = code.inFolder, own = Object.create(Access.prototype);
  Object.assign(own, { labelService: { getUriLabel: uri => uri.path.slice(1).replaceAll('/', slash) }, editorGroupService: {}, configurationService: { getValue: () => ({}) } });
  const all = symbols.map(([name, kind, containerName, path]) => ({ name, kind, containerName, location: { uri: code.uri.URI.file('/' + path), range: {} } }));
  const provider = code.providers.WorkspaceSymbolProviderRegistry.register({ provideWorkspaceSymbols: async () => all });
  const found = await own.doGetSymbolPicks(code.files.prepareQuery(typed.trim()), { skipSorting: true }, token);
  provider.dispose();
  return [typed, symbols, found.map(row => [all.indexOf(row.symbol), row.score ?? 0, spans(row.highlights.label ?? []), spans(row.highlights.description ?? [])])];
}

const model = text => { const lines = text.split('\n'); return { getLineCount: () => lines.length, getLineContent: line => lines[line - 1], getOptions: () => ({ tabSize: 4 }) }; };
const region = ['^\\s*//\\s*#?region\\b', '^\\s*//\\s*#?endregion\\b'];

/** Parts that fold by their indentation. */
function folds(code, text, offSide, marked, limit) {
  const all = code.folds.computeRanges(model(text), offSide, marked ? { start: new RegExp(region[0]), end: new RegExp(region[1]) } : undefined, { limit, update() {} });
  return [text, offSide, marked, limit, Array.from({ length: all.length }, (_, at) => [all.getStartLineNumber(at) - 1, all.getEndLineNumber(at) - 1])];
}

/** Names in the minimap, also the ones outside of a comment. */
function headers(code, text, start, mark, [open, close] = []) {
  const all = code.headers.findSectionHeaders(model(text), { foldingRules: start ? { markers: { start: new RegExp(start), end: /$^/ } } : undefined, findRegionSectionHeaders: true, findMarkSectionHeaders: true,
    markSectionHeaderRegex: mark, blockCommentStartToken: open, blockCommentEndToken: close });
  return [text, start, mark, open ? [open, close] : null, all.map(header => [header.range.startLineNumber - 1, header.text, header.hasSeparatorLine, header.shouldBeInComments])];
}

/** Files under others, both in the order of their names. */
function nests(code, patterns, names) {
  const trie = new code.nests.ExplorerFileNestingTrie(patterns), found = trie.nest(names, 'folder');
  return [patterns, names, [...found].map(([parent, own]) => [parent, [...own].sort()]).sort(([a], [b]) => a < b ? -1 : 1)];
}

exports.examples = code => exports.many(code, 150, numbers(1));

function numbers(seed) {
  return () => {
    seed = seed + 0x6D2B79F5 | 0;
    let t = Math.imul(seed ^ seed >>> 15, 1 | seed);
    t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
    return ((t ^ t >>> 14) >>> 0) / 4294967296;
  };
}

const usual = '\\bMARK:\\s*(?<separator>-?)\\s*(?<label>.*)$';

/** Random ones. */
exports.many = async (code, count, random) => {
  const below = n => Math.floor(random() * n), pick = list => list[below(list.length)];
  const each = async make => { const all = []; while (all.length < count) all.push(await make()); return all; }, times = (n, make) => Array.from({ length: n }, make);
  const parts = ['get', 'Set', 'file', 'File', 'Name', 'window', 'URL', 'XMLHttp', 'item', 'a', 'b', 'A', 'test', 'to', 'String', 'x', '2', '10', 'é', 'Über', 'со', 'main', 'index', 'config', 'log'];
  const name = signs => times(1 + below(4), () => pick(parts) + pick(signs)).join('').replace(/[^\w)]$/, '') || 'a';
  // Some letters of a name, often in their order.
  const some = text => {
    const kind = below(6);
    if (kind === 0) return pick(parts);
    if (kind === 1) { const at = below(text.length); return text.slice(at, at + 1 + below(6)); }
    let own = [...text].filter(() => below(3) === 0).join('') || text[0] || 'a';
    if (kind === 2) own = own.toLowerCase();
    if (kind === 3 && own.length > 2) { const at = below(own.length - 1); own = own.slice(0, at) + own[at + 1] + own[at] + own.slice(at + 2); }
    return own;
  };
  const titles = ['View', 'Toggle', 'Git', 'Pull', 'Open', 'File', 'Close', 'All', 'Editors', 'in', 'Group', 'Größe', 'Zeile', 'café', 'the', 'Sort', 'Lines'];
  const title = () => times(1 + below(5), () => pick(titles) + pick([' ', ' ', ' ', ': ', '-', '... ', '/'])).join('').trim();
  const folder = ['src', 'lib', 'vs', 'base', 'test', 'common', 'browser', 'a', 'b', 'node_modules', 'editor', 'my app'], ends = ['.ts', '.js', '.test.ts', '.d.ts', '', '.md', '.css'];
  const path = () => [...times(below(4), () => pick(folder)), name(['', '', '-', '_', '.']) + pick(ends)].join(slash);
  const typed = paths => {
    const own = pick(paths), kind = below(8);
    if (kind === 0) return own;
    if (kind === 1) return own.split(slash).at(-1);
    if (kind === 2) return `${some(own)} ${pick(folder)}`;
    if (kind === 3) return `"${some(own)}"`;
    if (kind === 4) return `${pick(folder)}/${some(own.split(slash).at(-1))}`;
    if (kind === 5) return `${some(own)}${pick(['#', '*', '…', ' ', '\\', '/'])}${pick(['', 'a'])}`;
    return some(own.split(slash).at(-1));
  };
  const line = () => pick(['', '', '\t', '    ', '    ', '        ', '  ', '\t\t', ' \t', '            ']) + pick(['', '', ' ', 'a', 'b {', '}', 'c:', 'd', '// #region x', '//endregion', '// #endregion', '// region']);
  const mark = () => pick(['', '', 'let a;', '\t'])
    + pick(['// ', '/* ', '<!-- ', '//', '# ', '/* a */ ', '', '/** ']) + pick(['MARK:', 'MARK: ', 'MARK: - ', 'MARK:-', 'MARK: -- ', 'xMARK: ', 'mark: ', '#region ', '#region', 'region ', '#region - ', 'MARK : ', 'a MARK: b MARK: '])
    + pick(['', '', 'Name', 'Two words', '-Name-', '--', '- x', 'a */ b', 'über', '  a  ']) + pick(['', '', ' */', ' -->', '-->', '*/', '->', ' ', ' */ let b;']);
  const symbol = () => [`${pick(['', '', '', ' '])}${pick([title, () => name(['', '', '_', '.'])])()}`, below(26), pick([undefined, undefined, name(['', '.']), title()])];
  const wanted = symbols => { const [own, , around] = pick(symbols), text = some(own.trim()).trim() || 'a'; return pick([text, text, `${text} ${some(around ?? 'Editor')}`, `${own} ${pick(folder)}`, `${text} ${pick(folder)} ${some(around ?? 'a')}`, '', `"${text}"`, `${text}#`]); };
  const several = '(?:^//\\s*-+\\s*\\n)?^//\\s*(?<separator>=?)(?<label>[A-Z]\\w*)\\n//\\s*-+$';
  const base = ['a', 'b', 'index', 'app', 'package', '.env', 'a.b'], tail = ['.ts', '.js', '.d.ts', '.test.ts', '.json', '', '.min.js', '.js.map'];
  const parent = ['*.ts', '*.js', '*', 'package.json', 'a.*', '*.test.ts', '.env', '*.b.ts', 'index*', '*.'], child = ['${capture}.js', '${capture}.d.ts', '$(capture).*.ts', '${basename}.*', '${basename}*.${extname}', '${capture}.min.js', '*.map', '*', 'package.json',
    '${dirname}.*', '${capture}.js.map', '$(basename).test.$(extname)', '.env*', '${capture}*', '*${capture}', '${extname}.ts'];
  const sections = {
    letters: each(() => { const word = name(['', '', '_', '-', '.', ' ', '(', ':', '$']); return letters(code, some(word), word, !below(2), !below(2)); }),
    words: each(() => { const own = title(), kind = below(4); return words(code, kind === 0 ? some(own) : kind === 1 ? own.split(/[ :/-]+/).map(word => word[0] ?? '').join(pick(['', ' '])) : own.split(' ').map(word => word.slice(0, 1 + below(3))).join(pick(['', ' '])).toLowerCase(), own); }),
    texts: each(() => { const own = below(2) ? title() : name(['', '', '_', '.', ' ']); return text(code, below(5) ? some(own).trim() || 'a' : `${some(own)}*${pick(['', 'e', 's'])}`.trim(), own); }),
    picks: each(() => { const rows = times(2 + below(8), () => [pick([title, () => name(['', '', '_', '.', ' '])])(), pick(['', '', title()])]); return picks(code, some(pick(rows)[0]).trim() || 'a', rows); }),
    inFile: each(() => { const symbols = times(1 + below(8), symbol); return inFile(code, pick(['', '', '', ':']) + wanted(symbols), symbols); }),
    inFolder: each(() => { const symbols = times(1 + below(8), () => [...symbol(), path().replaceAll(slash, '/')]); return inFolder(code, wanted(symbols), symbols); }),
    files: each(() => { const paths = [...new Set(times(2 + below(7), path))]; return files(code, typed(paths), paths); }),
    folds: each(() => folds(code, times(2 + below(18), line).join('\n'), !below(2), !below(2), below(4) ? 5000 : 1 + below(4))),
    headers: each(() => headers(code, times(1 + below(5), mark).join('\n'), pick([undefined, '^\\s*//\\s*#?region\\b', '^\\s*#pragma\\s+region\\b', '^\\s*<!--\\s*#region\\b(?<label>.*?)-->', '#region\\s*(?<label>-*\\s*\\w*)']),
      pick([usual, usual, usual, '\\bMARK:\\s*(?<label>.*)$', '^<!--\\s*MARK:\\s*(?<label>.*)$', several, 'a']), pick([[], ['/*', '*/'], ['<!--', '-->'], ['"""', '"""']]))),
    nests: each(() => nests(code, [...new Map(times(1 + below(4), () => [pick(parent), times(1 + below(3), () => pick(child))]))], [...new Set(times(2 + below(8), () => pick(base) + pick(tail)))])),
  };
  for (const name of Object.keys(sections)) sections[name] = await sections[name];
  return sections;
};
