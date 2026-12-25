// Names, labels and patterns of files, and what the fields of a search mean.
exports.modules = {
  comparers: 'base/common/comparers.ts', labels: 'base/common/labels.ts', glob: 'base/common/glob.ts',
  replace: 'workbench/services/search/common/replace.ts', query: 'workbench/services/search/common/queryBuilder.ts',
  uri: 'base/common/uri.ts', resources: 'base/common/resources.ts', workspace: 'platform/workspace/common/workspace.ts',
};

const orders = ['compareFileNames', 'compareFileNamesDefault', 'compareFileNamesUpper', 'compareFileNamesLower', 'compareFileNamesUnicode',
  'compareFileExtensions', 'compareFileExtensionsDefault', 'compareFileExtensionsUpper', 'compareFileExtensionsLower', 'compareFileExtensionsUnicode'];

// The place of a workspace, which the app has somewhere else.
const base = process.platform === 'win32' ? 'c:\\zz' : '/zz', slash = process.platform === 'win32' ? '\\' : '/';
const placed = text => text.replaceAll('$base', base.replaceAll('\\', '/'));

/** Which files a search looks at: what the arguments for ripgrep come to. */
function searched({ query, uri: { URI }, resources, workspace, glob }, roots, include, exclude, files) {
  const extUri = resources.extUriIgnorePathCase, options = { ignoreCase: true };
  const folders = roots.map(name => workspace.toWorkspaceFolder(URI.file(base + slash + name)));
  const builder = new query.QueryBuilder({ getValue: () => ({ editor: {}, search: {} }) },
    { getWorkspace: () => ({ folders }), getWorkbenchState: () => folders.length === 1 ? 2 : 3 }, { groups: [] }, { trace() {} },
    { resolvedUserHome: undefined, defaultUriScheme: 'file' }, { extUri });
  let found;
  try {
    found = builder.text({ pattern: 'x' }, folders.map(folder => folder.uri), { expandPatterns: true, ignoreGlobCase: true,
      includePattern: placed(include) || undefined, excludePattern: exclude ? [{ pattern: placed(exclude) }] : undefined });
  } catch (error) { return error.message; }
  const names = (one, two) => ({ ...one, ...two }), matches = (all, path) => Object.keys(all).length > 0 && !!glob.match(all, path, options);
  return files.filter(name => {
    const file = URI.file(base + slash + name.replaceAll('/', slash));
    const folder = found.folderQueries.find(({ folder }) => extUri.isEqualOrParent(file, folder));
    if (folder) {
      const path = extUri.relativePath(folder.folder, file), include = names(found.includePattern, folder.includePattern);
      return (!Object.keys(include).length || matches(include, path)) && !matches(names(found.excludePattern, folder.excludePattern?.[0]?.pattern), path);
    }
    // An open file outside of the workspace.
    return !folders.some(({ uri }) => extUri.isEqualOrParent(file, uri)) && !name.startsWith('unopened/')
      && (found.includePattern ? matches(found.includePattern, base + slash + name) : !found.usingSearchPaths) && !matches(names(found.excludePattern), base + slash + name);
  });
}

function sorted({ comparers }, names) {
  return Object.fromEntries(orders.map(order => [order, names.toSorted(comparers[order])]));
}

const replaced = ({ replace }, pattern, text, template, keeps) => {
  // VS Code fails if a group is shorter than what changes its case.
  try { return new replace.ReplacePattern(template, { pattern, isRegExp: true }).getReplaceString(text, keeps); } catch { return undefined; }
};

exports.examples = code => {
  const { glob, labels, comparers } = code;
  const names = ['.gitignore', '.env', '.a.b', '_test.ts', '(1).txt', '[x]', '~tmp', '$a', '1', '01', '2.ts', '02.ts', '10.ts', 'a', 'A', 'a.ts', 'A.ts', 'a.TS', 'a.d.ts', 'a b.ts', 'a_b.ts',
    'a-b.ts', 'ab.ts', 'aB.ts', 'AB', 'a9', 'a09', 'a10', 'éa', 'ea', 'Éa', 'ea.js', 'file (2).txt', 'file.txt', 'File1.txt', 'file2.txt', 'file10.txt', 'Makefile', 'README.md', 'Readme.md', 'readme.MD',
    'ø', 'o', 'p', 'ß', 'ss', 'ssa', 'sr', 'ñ', 'n', 'z.', 'æ', 'ae', 'af', 'привет', 'Привет', 'ёлка', 'ель', 'あ', 'ア', 'か', 'が', '日本', '本', '한국', 'x.test.js', 'x.js', 'x.', 'x..js', 'i', 'ı', 'I', 'j'];
  const paths = ['a', 'a/b', 'a/B', 'a/b/c', 'A/b', 'a-b/c', 'a/a10', 'a/a9', 'src/x.ts', 'src/x', 'src/sub/a.ts', 'src2/a.ts', 'src10/a.ts', 'src/a.ts', 'src/é', 'src/f', 'z', '.a/z'];
  const shorts = [['a'], ['a', 'a/b', 'b'], ['a/b/c', 'd/b/c'], ['a/b/c', 'd/b/C'], ['a/b/c/d', 'a/x/c/d'], ['/a/b', '/b'], ['~/a/b/c', '~/d/b/c'], ['x:/a/b/c', 'x:/b/a/c', 'y:/a/b/c'], ['', 'a'], ['', ''],
    ['a/b/c', 'a/b/c'], ['src/vs/a', 'src/vs/b', 'test/vs/a'], ['a/b/c/', 'a/b/d/'], ['aa/b', 'a/b'], ['src/lib', 'lib'], ['http://a/b/c', 'http://a/x/c'], ['a/b/c/d/e', 'x/c/d/e', 'a/c/y/e'], ['/a', '/a/b/a', 'b/a'], ['b/c', 'xb/c']];
  const files = ['a.ts', 'A.TS', 'src/a.ts', 'src/b/a.ts', 'src\\a.ts', '.env', 'node_modules', 'node_modules/x/y.js', 'x/node_modules/y', 'a-b', 'b]', 'c^d', 'src', 'a.test.ts', 'foo/bar.ts', 'ab'];
  const globs = ['**/*.ts', '*.ts', '**/node_modules', '**/node_modules/**', 'node_modules/**', '**', '*', '**/*', 'src/**', 'src/*', 'src/**/*.ts', '**/src/**', '**/{src,foo}/*.ts', '{**/*.ts,**/.env}', '**/a.{ts,js}', 'a?b', '?.ts',
    '[ab].ts', '**/[!a]*', '**/[^a]*', '[a-c][]]', '[b]', '[', '{a.ts', 'a}b', '{a,b}*', '{a.ts,{src,foo}/*}', '**/*.{test.ts,js}', 'src/', '/src', ' *.ts ', '', '**.ts', 'src**', '**/**/a.ts', 'a[/]ts', 'c[^]d', 'a[.-]b', '[ab', '\\src'];
  const found = globs.flatMap(pattern => [[pattern, false, files.filter(path => glob.match(pattern, path))], [pattern, true, files.filter(path => glob.match(pattern, path, { ignoreCase: true }))]]);
  const templates = ['x', '$1', '$2$1', '$0', '$&', '$0$&', '$$', '$1$$', '$`$1', "$1$'", '$3', '$12', '$01', '$123', '$1$123', '\\n', '\\t\\\\', '\\r', '\\', '$', '$1$', '\\$1', '\\u$1', '\\U$1', '\\l$2', '\\L$2', '\\u\\u$2x', '\\l\\U$2', '\\u$3', '\\u$1-\\l$2',
    '\\U$0', '${1}', '${key}', '$<key>', '$1$<key>', '$1$<no>', 'x$1\\', '$\\n', 'one-two', '-$1_'];
  const texts = [['(\\w+)-(\\w*)', 'foo-Bar'], ['(?<key>.)(.+)', 'Éclair'], ['(a)|(b)', 'b'], ['(.+)', 'FOO_BAR-x']];
  const looked = ['pr1/a.ts', 'pr1/src/a.ts', 'pr1/src/deep/b.js', 'pr1/lib/src/c.ts', 'pr1/x.ts/d', 'pr2/a.ts', 'pr2/src/e.test.ts', 'pr2/.env', 'other/a.ts', 'unopened/a.ts'];
  const one = ['pr1'], both = ['pr1', 'pr2'];
  const fields = [['', ''], ['*.ts', ''], ['src', ''], ['src/', ''], ['src/deep', ''], ['.ts', ''], ['.js, .env', ''], ['*.{ts,js}', ''], ['SRC', ''], ['src\\deep', ''], ['', 'src'], ['', '*.ts, .js'], ['./src', ''], ['./src/*.ts', ''], ['./src, *.js', ''], ['./', ''],
    ['../other', ''], ['..', '*.ts'], ['../unopened/*.ts', ''], ['$base/pr1/src', ''], ['$base/other, *.ts', ''], ['$base/unopened', ''], ['$base', 'src'], ['src', './src/deep'], ['', './lib/**/*.ts'], ['**/deep/**', ''], ['x.ts', '']];
  const several = [['', ''], ['*.ts', ''], ['./pr1', ''], ['./pr2/src', ''], ['./pr2/*.ts', ''], ['./pr1, *.js', ''], ['./pr2/src, .js', ''], ['', './pr1'], ['', './pr1/src'], ['./', ''], ['./*.ts', ''], ['./src', ''], ['', './none/x'], ['../other', ''], ['$base/pr2', '*.ts'], ['$base/pr1/src, $base/pr2', '']];
  return {
    names: Object.entries(sorted(code, names)),
    paths: [paths.toSorted((a, b) => comparers.comparePaths(a.replaceAll('/', slash), b.replaceAll('/', slash)))],
    shorten: shorts.flatMap(paths => ['/', '\\'].map(sign => { const own = paths.map(path => path.includes('://') ? path : path.replaceAll('/', sign)); return [own, sign, labels.shorten(own, sign)]; })),
    files, globs: found,
    replace: templates.flatMap(template => texts.flatMap(([pattern, text]) => [false, true].map(keeps => [pattern, text, template, keeps, replaced(code, pattern, text, template, keeps)]))
      .filter(([pattern,,, keeps], ix) => ix === 0 || keeps === (pattern === '(.+)')).filter(row => row[4] !== undefined)),
    places: [one, both].flatMap(roots => (roots === one ? fields : several).map(([include, exclude]) => [roots, include, exclude, searched(code, roots, include, exclude, looked)])),
    looked,
  };
};

/** Random ones. */
exports.many = (code, count, random) => {
  const below = n => Math.floor(random() * n), pick = list => list[below(list.length)];
  const letters = [...'aAbBzZ1290éÉäßøæ_-. ()[]{}+=#@$~&!,;%^\'日本あアがк', '.ts', '.TS', 'foo', 'Foo', '10', '002'];
  const word = () => Array.from({ length: 1 + below(4) }, () => pick(letters)).join('');
  const words = ['a', 'b', 'foo', '.ts', 'x.ts', 'node_modules', '.git', 'a.b', 'p-1', 'c d', '(y)', '+', '&&'];
  const part = deep => Array.from({ length: 1 + below(3) }, () => {
    const kind = below(14);
    if (kind < 3) return '*';
    if (kind === 3) return '?';
    if (kind === 4) return pick(['[ab]', '[!a]', '[^b]', '[a-z]', '[]a]', '[a/b]', '[', '[&~]', '[a-]']);
    if (kind === 5 && deep) return `{${Array.from({ length: 1 + below(3) }, () => pattern(deep - 1)).join(',')}}`;
    return kind === 6 ? pick(['{', '}', ']', ',', '**', '\\', '!']) : pick(words);
  }).join('');
  const pattern = deep => Array.from({ length: 1 + below(3) }, () => below(3) ? part(deep) : '**').join('/');
  const path = pattern => pattern.replace(/\*\*/g, () => pick(['a', 'a/b', 'foo'])).replace(/\*/g, () => pick(['', 'x', 'foo'])).replace(/\?/g, 'q').replace(/\{([^{}]*)\}/g, (_, x) => pick(x.split(','))).replace(/\[(.)[^\]]*\]/g, '$1');
  const each = make => Array.from({ length: count }, make);
  return {
    names: each(() => { const pair = [word(), word()]; return [pair, Object.fromEntries(orders.map(order => [order, Math.sign(code.comparers[order](...pair))]))]; }),
    globs: each(() => { const own = pattern(2), file = path(below(2) ? own : pattern(1)); return [own, file, code.glob.match(own, file)]; }),
    shorten: each(() => { const paths = Array.from({ length: 1 + below(4) }, () => Array.from({ length: 1 + below(5) }, () => pick(['a', 'b', 'ab', 'src', ''])).join('/')); return [paths, code.labels.shorten(paths, '/')]; }),
  };
};
