// The links in lines of a terminal, what a click on a word looks for, and the order of suggestions.
const links = 'workbench/contrib/terminalContrib/links/browser/', suggest = 'workbench/contrib/terminalContrib/suggest/browser/';
exports.modules = {
  parse: `${links}terminalLinkParsing.ts`, local: `${links}terminalLocalLinkDetector.ts`, multi: `${links}terminalMultiLineLinkDetector.ts`,
  uris: `${links}terminalUriLinkDetector.ts`, word: `${links}terminalWordLinkDetector.ts`, resolver: `${links}terminalLinkResolver.ts`,
  openers: `${links}terminalLinkOpeners.ts`, resources: 'base/common/resources.ts',
  model: `${suggest}terminalCompletionModel.ts`, item: `${suggest}terminalCompletionItem.ts`, simple: 'workbench/services/suggest/browser/simpleCompletionModel.ts',
};
// Paths mean something else on Windows.
exports.systems = ['linux', 'win32'];

// A folder ends with a slash.
const world = ['/', '/work/', '/work/a.ts', '/work/src/', '/work/src/b.rs', '/work/my file.txt', '/work/src/my dir/', '/work/src/my dir/c d.ts', '/home/me/', '/home/me/n.txt',
  '/work/(web)/[id].ts', '/abs/', '/abs/f.log', '/work/b/foo.c', '/work/foo.c', "/work/it's.ts", '/work/f.', '/work/12'];

const log = { trace() {}, warn() {} }, space = { getWorkspace: () => ({ folders: [] }) };
const windows = () => process.platform === 'win32';
const native = path => windows() ? `C:${path.replaceAll('/', '\\')}` : path;
/** As the app writes it: with slashes, and without the drive. */
const plain = path => path.replace(/^\/?[cC]:/, '').replaceAll('\\', '/').replace(/(.)\/$/, '$1');

/** Lines of a terminal without colors. */
function terminal(...lines) {
  const cols = Math.max(...lines.map(line => line.length)) + 3, no = () => 0;
  const rows = lines.map(line => ({ isWrapped: false, translateToString: (trim, from = 0, to = cols) => { const part = line.padEnd(cols).slice(from, to); return trim ? part.trimEnd() : part; },
    getCell: x => x < cols ? { isBold: no, isInverse: no, isStrikethrough: no, isUnderline: no, isDim: no, isItalic: no, getWidth: () => 1, getChars: () => line[x] ?? ' ' } : undefined }));
  return { cols, rows, buffer: { active: { getLine: y => rows[y] } } };
}

async function linked(code, text, { above, folder } = {}) {
  const known = new Map(world.map(path => [plain(path), path.endsWith('/')]));
  const files = { async stat(uri) {
    const path = plain(code.resources.normalizePath(uri).path);
    if (uri.authority || !known.has(path)) throw Error('Not here');
    return { isDirectory: known.get(path) };
  } };
  const xterm = above === undefined ? terminal(text) : terminal(above, text), { rows } = xterm, y = rows.length - 1;
  const cwd = folder && native(folder), known_folder = { has: () => !!cwd, get: () => cwd && { getCwdForLine: () => cwd } };
  const manager = { os: windows() ? 1 : 3, initialCwd: native('/work'), userHome: native('/home/me') };
  const resolver = new code.resolver.TerminalLinkResolver(files), identity = { extUri: code.resources.extUri };
  const detectors = [...above === undefined ? [] : [new code.multi.TerminalMultiLineLinkDetector(xterm, manager, resolver, log, identity, space)],
    new code.local.TerminalLocalLinkDetector(xterm, known_folder, manager, resolver, log, identity, space), new code.uris.TerminalUriLinkDetector(xterm, manager, resolver, log, identity, space)];
  const result = [];
  for (const detector of detectors) for (const link of await detector.detect([rows[y]], y, y)) {
    const kind = link.type?.id ?? link.type, { startLineNumber, startColumn, endLineNumber, endColumn } = link.selection ?? {};
    const end = link.parsedLink ? link.parsedLink.suffix : code.parse.getLinkSuffix(link.text);
    const place = kind !== 'LocalFile' ? null : link.selection ? [startLineNumber, startColumn, endLineNumber, endColumn] : end?.row === undefined ? null : [end.row, end.col, end.rowEnd, end.colEnd];
    const span = [link.bufferRange.start.x - 1, link.bufferRange.end.x];
    // The first one gets the click.
    if (result.some(other => other[0] < span[1] && span[0] < other[1])) continue;
    result.push([...span, kind === 'Url' ? 'address' : kind === 'LocalFile' ? 'file' : 'folder', kind === 'Url' ? link.text : plain(link.uri.path), place && place.map(n => n ?? null)]);
  }
  return result.sort((a, b) => a[0] - b[0]);
}

async function wanted(code, text) {
  const xterm = terminal(text);
  const settings = { getValue: () => ({ wordSeparators: ' ()[]{}\',"`─‘’“”|' }), onDidChangeConfiguration: () => ({ dispose() {} }) };
  const none = { has: () => false }, files = { async stat() { throw Error('Not here'); } }, result = [];
  for (const link of new code.word.TerminalWordLinkDetector(xterm, settings, { urlProtocol: 'code-oss' }).detect(xterm.rows, 0, 0)) {
    let looked;
    await new code.openers.TerminalSearchLinkOpener(none, native('/work'), {}, {}, () => windows() ? 1 : 3, files, { createInstance: () => ({ file: () => ({}) }) },
      { quickAccess: { show: text => { looked = text; } } }, { fileSearch: async () => ({ results: [] }) }, log, {}, space).open(link);
    if (link.text) result.push([link.text, looked]);
  }
  return result;
}

const FILE = 0, FOLDER = 1, METHOD = 2, ARGUMENT = 4, OPTION = 5, BRANCH = 11;
function ordered(code, line, start, separator, items) {
  const rows = items.map(([label, kind, note], ix) => Object.assign(new code.item.TerminalCompletionItem({ label: note ? { label, description: note } : label, kind, provider: 'x', replacementRange: [start, line.length] }, separator), { ix }));
  return new code.model.TerminalCompletionModel(rows, new code.simple.LineContext(line, 0)).items.map(row => items[row.ix][0]);
}

exports.examples = async code => {
  const places = ['', ':3', ':3:4', ':3:4-5', ':3:4-6.7', ':3.4', ' 3', '#3', '",3', ', line 3', ', line 3, column 4', '" on line 3', ': line 3', '(3)', '(3,4)', '[3, 4]', ' (3:4)', ': (3)', ':3: error', '(3,4): x', ':', ':in', ' line 3 col 4', '\u00a0(3)', '#3:4', ':3/', '(3'];
  const lines = [...places.map(place => [`a.ts${place}`]), ['src'], ['src/b.rs'], ['./a.ts'], ['../work/a.ts'], ['~/n.txt'], ['/abs/f.log.'], ['nope.ts'], ['a.ts nope.ts src/b.rs:1'], ['"a.ts"'], ["'a.ts':3"], ['(a.ts)'], ['[a.ts]'], ['<a.ts>'], ['a.ts|src'], ['`a.ts`'], ["it's.ts:3"],
    ['(web)/[id].ts'], ['my file.txt'], ['my file.txt:3'], ['  File "my file.txt", line 3'], [' FILE  my file.txt:3'], ['src/my dir/c d.ts: error'], ['--- a/a.ts'], ['+++ b/src/b.rs'], ['diff --git a/a.ts b/src/b.rs'], ['b/foo.c'], ['f.'], ['12'], ['b.rs', { folder: '/work/src' }],
    ['3:4  error', { above: 'src/b.rs' }], ['  12:x', { above: 'src/b.rs' }], ['3:', { above: '4: y' }], ['@@ -8,11 +8,12 @@ fn', { above: '+++ b/src/b.rs' }], ['@@ -1 +1 @@', { above: '+++ b/src/b.rs' }], ['3:4', { above: 'nope' }],
    ['http://a.b/c?d=1#x'], ['(https://a.b/c).'], ['https://a.b/(c)'], ['"https://a.b/c",'], ['https://a.b/c]'], ['see https://a.b, or a.ts'], ['http://localhost:80/'], ['file:///abs/f.log'], ['HTTPS://a.b/c'], ['https:/a.b'], ['mailto:a@b.c'], ['https://a.b/é。x']];
  // Code - OSS compares folders with different slashes on Windows, and finds nothing there.
  if (!windows()) lines.push(['work/src/b.rs', { folder: '/work' }]);
  if (windows()) lines.push(['C:\\work\\a.ts:3'], ['c:/work/src/b.rs(3,4)'], ['.\\src\\b.rs'], ['src\\b.rs:3:4'], ['C:\\work>'], ['PS C:\\work\\src\\my dir> ls'], ['file:///c:/abs/f.log'], ['~\\n.txt'], ['C:\\work\\my file.txt']);
  const words = ['foo', 'foo bar', 'foo:3', 'foo:3:4', 'foo.', './foo', '../foo/x', 'foo,', '"foo.ts:3"', "it's", 'foo(3,4)', 'foo[3]', 'foo:in', '/x/y', '~/foo', 'a/b c/d:5', 'foo:', 'foo::bar', 'foo=bar', '#foo'];
  const names = [['git', METHOD], ['gitk', METHOD], ['Git', METHOD], ['gti', METHOD], ['git-gui', METHOD, 'x'], ['a.sh', FILE], ['a.txt', FILE], ['a.exe', FILE], ['a.ps1', FILE], ['__x__', FILE], ['.env', FILE], ['é', ARGUMENT], ['e', ARGUMENT], ['f', ARGUMENT],
    ['main', BRANCH], ['master', BRANCH], ['feature/x', BRANCH], ['--all', OPTION], ['-a', OPTION], ['run2', ARGUMENT], ['run10', ARGUMENT], ['ß', ARGUMENT], ['Zoo', ARGUMENT]];
  const some = kinds => names.filter(([, kind]) => kinds.includes(kind));
  const orders = [['', 0, some([METHOD])], ['g', 0, some([METHOD])], ['gi', 0, some([METHOD])], ['', 0, some([FILE])], ['a', 0, some([FILE])], ['cat ', 4, some([FILE, ARGUMENT])], ['git ', 4, some([ARGUMENT, OPTION])], ['git m', 4, some([BRANCH])], ['git ', 4, some([BRANCH, OPTION])],
    ['git -', 4, some([OPTION, ARGUMENT])], ['x r', 2, some([ARGUMENT])], ['cd ', 3, [['a/', FOLDER], ['.a/', FOLDER], ['_b/', FOLDER], ['b/', FOLDER], ['../', FOLDER], ['./', FOLDER], ['~', FOLDER], ['Ä/', FOLDER], ['b/c/', FOLDER]]]];
  const answers = async (list, make) => { const all = []; for (const row of list) all.push(await make(...row)); return all; };
  const system = windows() ? 'windows' : 'unix';
  return {
    world: windows() ? [] : world,
    [`links ${system}`]: await answers(lines, async (text, options = {}) => [text, options.above ?? null, options.folder ?? null, await linked(code, text, options)]),
    ...windows() ? {} : {
      words: await answers(words.map(text => [text]), async text => [text, await wanted(code, text)]),
    },
    [`orders ${system}`]: orders.map(([line, start, items]) => [line, start, items, ordered(code, line, start, '/', items)]),
  };
};
