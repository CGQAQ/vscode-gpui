// Searches in a window with a folder of another computer. They look there and
// never at the files of this one.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildServer } from '../build-server.mjs';
import { launch, project } from './helpers.mjs';

const server = await buildServer();
const fixture = join(import.meta.dirname, 'remote-fixture');
const address = path => `vscode-remote://test%2Bbox${pathToFileURL(path).pathname.replace(/^\/([A-Z]):/i, (_, drive) => `/${drive.toLowerCase()}%3A`)}`;

const code = `const { commands, window, workspace, RelativePattern } = require('vscode');
exports.activate = context => {
  const name = context.extension.id.slice(5), say = value => window.showInformationMessage(JSON.stringify(value));
  const names = async (...args) => (await workspace.findFiles(...args)).map(uri => uri.scheme + ' ' + workspace.asRelativePath(uri)).sort();
  context.subscriptions.push(commands.registerCommand(name + '.run', async () => {
    const found = [], [folder] = workspace.workspaceFolders;
    await workspace.findTextInFiles({ pattern: 'needle' }, { include: '**/*.ts' }, ({ uri, ranges }) => found.push([uri.scheme, workspace.asRelativePath(uri), [ranges].flat()[0].start.line]));
    say([await names('**/*.ts'), await names(new RelativePattern(folder, 'src/*')), await names('**/*.ts', undefined, 1).then(all => all.length), found]);
  }));
};`;

test('searches look in the folder of another computer', async t => {
  const there = realpathSync.native(mkdtempSync(join(tmpdir(), 'code-gpui-test-'))), files = join(there, 'files');
  const p = project(t);
  t.after(async () => {
    for (const stop of p.hosts) await stop();
    rmSync(there, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  });
  const install = (dir, name, more) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'package.json'), JSON.stringify({ publisher: 'test', name, version: '1.0.0', engines: { vscode: '^1.90.0' }, main: './main.js',
      enabledApiProposals: ['findTextInFiles'], contributes: { commands: [{ command: name + '.run', title: 'Run' }] }, ...more }));
    writeFileSync(join(dir, 'main.js'), code);
  };
  const far = join(there, 'far'), copy = join(p.dir, 'copy'), near = join(p.dir, 'near');
  install(far, 'far');
  install(copy, 'far');
  install(near, 'near', { extensionKind: ['ui'] });
  const put = (root, name, text) => {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    writeFileSync(join(root, name), text);
  };
  put(files, 'src/main.ts', 'one\ntwo needle é needle\nthree\nfour\n');
  put(files, 'src/open.ts', 'needle on the disk\n');
  put(files, 'docs/a.md', '# Needle\n');
  put(files, 'node_modules/x/index.ts', 'needle\n');
  put(files, 'out/main.ts', 'needle\n');
  put(files, 'hidden/main.ts', 'needle\n');
  put(files, '.gitignore', 'out\n');
  put(files, '.vscode/settings.json', '{ "search.exclude": { "hidden": true } }');
  put(p.root, 'here.ts', 'needle of this computer\n');
  p.env = { CODE_GPUI_WORKSPACE_FOLDERS: '[]', CODE_GPUI_TEST_SERVER: server, CODE_GPUI_TEST_THERE: there,
    CODE_GPUI_RESTRICTED: JSON.stringify({ support: {}, inside: [], remote: 'test+box', granted: true, folder: { uri: address(files), name: 'files' },
      far: { first: 2, extensions: [{ location: address(far), builtin: false }] } }) };
  const h = await launch(t, p, fixture, near, copy);
  const root = address(files) + '/', short = uri => uri.startsWith(root) ? uri.slice(root.length) : uri;

  /** What has come before the end. */
  async function* all(type) { while (h.pendingTypes().includes(type)) yield await h.next(type); }
  let last = 0;
  const query = { pattern: { pattern: 'needle' }, include: '', exclude: '', open: [], most: 100 };
  async function search(more) {
    const id = ++last, found = {};
    h.send({ type: 'searchThere', id, query: { ...query, ...more } });
    const end = await h.next('searchedThere');
    assert.equal(end.id, id);
    for await (const { path, lines } of all('foundThere')) (found[short(path)] ??= []).push(...lines);
    return { ...end, found };
  }
  // The question comes before anybody can answer it.
  const first = search({});
  h.send({ type: 'there', version: '1.150.0', commit: 'c1c08d4' });
  const { found, limited, error, paths } = await first;
  assert.deepEqual([Object.keys(found).sort(), limited, error, paths], [['docs/a.md', 'src/main.ts', 'src/open.ts'], false, undefined, []]);
  assert.deepEqual(found['src/main.ts'], [{ text: 'two needle é needle', found: [[1, 4, 1, 10, 0, 4, 0, 10], [1, 13, 1, 19, 0, 13, 0, 19]] }]);

  const names = async more => Object.keys((await search(more)).found).sort();
  assert.deepEqual(await names({ pattern: { pattern: 'needle', isCaseSensitive: true } }), ['src/main.ts', 'src/open.ts']);
  assert.deepEqual(await names({ pattern: { pattern: 'Needle' }, smartCase: true }), ['docs/a.md']);
  assert.deepEqual(await names({ include: '*.md' }), ['docs/a.md']);
  assert.deepEqual(await names({ include: './out' }), ['out/main.ts']);
  assert.deepEqual(await names({ include: './src', exclude: 'main.*' }), ['src/open.ts']);
  assert.deepEqual(await names({ all: true }), ['docs/a.md', 'hidden/main.ts', 'node_modules/x/index.ts', 'out/main.ts', 'src/main.ts', 'src/open.ts']);
  const around = await search({ include: 'main.ts', context: 1 });
  assert.deepEqual(around.found['src/main.ts'].map(line => line.line ?? line.found[0][0] + 1), [1, 2, 3]);
  assert.deepEqual((await search({ pattern: { pattern: 'n(e+)dle\\s', isRegExp: true } })).found['src/open.ts'], [{ text: 'needle on the disk', found: [[0, 0, 0, 7, 0, 0, 0, 7]] }]);
  assert.match((await search({ pattern: { pattern: 'n(', isRegExp: true } })).error, /^Regex parse error/);
  assert.equal((await search({ most: 1 })).limited, true);

  // The window looks at open files itself, if the search counts them. As in VS
  // Code they can lie outside of the folder.
  const open = ['src/open.ts', 'out/main.ts', 'node_modules/x/index.ts', 'src/new.ts'].map(name => root + name).concat('vscode-remote://test%2Bbox/elsewhere/a.ts');
  assert.deepEqual((await search({ open })).paths.map(short), ['src/open.ts', 'out/main.ts', 'src/new.ts', open.at(-1)]);
  const only = await search({ open, include: './src', onlyOpen: true });
  assert.deepEqual([only.paths.map(short), only.found], [['src/open.ts', 'src/new.ts'], {}]);

  // The window has another question already, so nobody hears of this one.
  h.send({ type: 'searchThere', id: ++last, query });
  h.send({ type: 'forgetSearch', id: last });
  assert.deepEqual(await names({ include: './docs' }), ['docs/a.md']);

  // Quick Open has a list of all names.
  const list = async (id, ignored) => {
    h.send({ type: 'listThere', id, ignored });
    assert.equal((await h.next('searchedThere')).error, undefined);
    const listed = [];
    for await (const { paths } of all('namesThere')) listed.push(...paths.map(short));
    return listed.sort();
  };
  const listed = ['.gitignore', '.vscode/settings.json', 'docs/a.md', 'side.txt', 'src/main.ts', 'src/open.ts'];
  assert.deepEqual(await list(90, false), listed);
  // Explorer also finds what Git ignores, but not what the settings exclude.
  assert.deepEqual((await list(91, true)).filter(name => !listed.includes(name)), ['out/main.ts']);

  for (const side of ['far', 'near']) {
    h.send({ type: 'command', id: side + '.run', args: [] });
    const [all, inFolder, one, matches] = await h.message();
    const ofAll = ['hidden/main.ts', 'node_modules/x/index.ts', 'out/main.ts', 'src/main.ts', 'src/open.ts'];
    const scheme = side === 'far' ? 'file ' : 'vscode-remote ';
    assert.deepEqual([all, inFolder, one], [ofAll.map(name => scheme + name), ['src/main.ts', 'src/open.ts'].map(name => scheme + name), 1], side);
    // Without other options it leaves out what .gitignore has, and nothing else.
    assert.deepEqual(matches.map(match => match.slice(1)).sort(), [['hidden/main.ts', 0], ['node_modules/x/index.ts', 0], ['src/main.ts', 1], ['src/open.ts', 0]], side);
  }
});
