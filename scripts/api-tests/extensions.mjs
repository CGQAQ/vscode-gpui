// The tests that VS Code has for its built-in extensions, for those that the
// app has. They test the code that the app is built with.
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import * as small from '../../host/build-extensions.mjs';
import { read as emmet } from '../../host/build-emmet.mjs';
import { alias as markdown, protocol } from '../../host/build-markdown.mjs';
import { quiet, read as typescript } from '../../host/build-typescript.mjs';

const host = resolve(import.meta.dirname, '../../host');
const standIn = name => join(host, 'stand-ins', name);

/** One of the small extensions of build-extensions.mjs. */
function ordinary(name, more) {
  const { packages, changes } = small.extensions[name];
  const alias = Object.entries({ ...small.standIns, ...packages }).map(([id, file]) => [id, standIn(file)]);
  return { alias: Object.fromEntries(alias), read: path => small.read(path, changes), ...more };
}

// The library of the Git extension starts Git through the window. The tests
// themselves start it as usual, also to see whether there is one.
const starts = `
import { spawn as usual } from 'node:child_process';
import { spawn as inWindow } from ${JSON.stringify(join(host, 'src/git/process.mjs'))};
export { exec, execFile } from 'node:child_process';
export const spawn = (program, args, options) => (args[0] === '--version' ? usual : inWindow)(program, args, options);`;
const window = {
  name: 'window', setup(build) {
    build.onResolve({ filter: /^child_process$/ }, ({ importer }) =>
      /[\\/]test[\\/]/.test(importer) ? undefined : { path: 'child_process', namespace: 'git' });
    build.onLoad({ filter: /.*/, namespace: 'git' }, () => ({ contents: starts, loader: 'js', resolveDir: host }));
    // The one that the app already uses. It writes a drive like this, and
    // Node.js would take another spelling for another file.
    const bridge = join(host, 'dist/git/bridge.cjs').replace(/^[A-Z]:/, drive => drive.toLowerCase());
    build.onResolve({ filter: /^\.\/bridge\.cjs$/ }, () => ({ path: bridge, external: true }));
  },
};

const settingsSync = 'Belongs to Settings Sync.';
const editor = 'The app has no visual editor for Markdown.';
const itself = 'The window does this itself, so the app is built without this code.';

const pages = `module.exports = require(${JSON.stringify(join(import.meta.dirname, 'pages.mjs'))});`;
const schemas = `module.exports = require(${JSON.stringify(join(import.meta.dirname, 'schemas.js'))});`;
const inside = 'Tests how VS Code stores this, not what it does.';

/**
 * `alias` are packages, `read` gives the text of a file, `left` are files
 * that don't fit, `workspace` is the folder to open, `node` runs without
 * the app, and `page` in a page of the app.
 */
export const extensions = {
  'css-language-features': {
    node: true, tests: 'server/src/test', packages: { 'nodeFs.js': pages, 'documentContext.js': pages },
  },
  'html-language-features': {
    node: true, tests: 'server/src/test',
    packages: Object.fromEntries(['node/nodeFs', 'utils/documentContext', 'modes/languageModes', 'modes/embeddedSupport',
      'modes/formatting', 'modes/htmlFolding', 'modes/selectionRanges', 'modes/semanticTokens'].map(name => [name + '.js', pages])),
    left: [[/^words/, inside]],
  },
  'json-language-features': { tests: 'client/src/test', packages: { schemaRequestTestUtils: schemas } },
  'configuration-editing': ordinary('configuration-editing', { left: [[/^importExportProfiles/, settingsSync]] }),
  emmet: { workspace: 'test-workspace', read: emmet },
  git: {
    // Each step starts Git several times, which takes long on a busy computer.
    seconds: 60,
    alias: {
      '@vscode/extension-telemetry': standIn('telemetry.mjs'), byline: standIn('byline.mjs'),
      'file-type': standIn('file-type.mjs'), which: standIn('which.mjs'),
    },
    plugins: [window],
    left: [[/^(?:askpassManager|blame|decorationProvider|gitEditor|hover|notificationSecurity|repositoryFileChange|timelineProvider|workspaceFolderRepositories|workspaceScan|worktree)/, itself]],
  },
  'git-base': ordinary('git-base'),
  npm: ordinary('npm'),
  'php-language-features': ordinary('php-language-features'),
  'terminal-suggest': ordinary('terminal-suggest'),
  ipynb: {
    alias: { 'detect-indent': standIn('detect-indent.mjs'), '@enonic/fnv-plus': standIn('fnv-plus.mjs') },
  },
  'notebook-renderers': {
    page: true, packages: { jsdom: 'exports.JSDOM = class { window = window; };' },
    // A page has its document already.
    read: path => readFileSync(path, 'utf8').replace('global.document = dom.window.document;', 'const global = globalThis;'),
  },
  'markdown-language-features': {
    workspace: 'test-workspace', alias: markdown,
    packages: { markdownEditorProtocol: protocol, '@vscode/markdown-it-katex': "exports.default = require('./src/formulas/markdown.mjs').formulas;" },
    left: [[/^(?:markdownEditor|lazyCodeBlock)/, editor]],
  },
  'typescript-language-features': {
    workspace: 'test-workspace', read: path => typescript(path).contents, packages: quiet,
  },
};
