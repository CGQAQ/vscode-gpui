// The extension loader, built-in workers and Emmet resolve files relative to
// Resources/host. Ship only these files, never the checkout's cache or tests.
import { constants, copyFileSync, lstatSync, mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { version as codeOSS } from '../host/code-oss.mjs';
import { searchFiles, searchPrograms } from '../host/build-search.mjs';

export const hostFiles = [
  'package.json', 'package-lock.json', 'dist/host.mjs', 'dist/link.mjs', 'dist/proxy-agent.cjs', 'dist/product.json',
  ...['emmet', 'typescript', 'markdown'].flatMap(name =>
    ['extension.cjs', 'package.json', 'package.nls.json'].map(file => 'dist/' + name + '/' + file)),
  'dist/typescript/jquery.d.ts',
  ...['extension.cjs', 'bridge.cjs', 'package.json'].map(file => 'dist/git/' + file),
  ...['extension.cjs', 'helper.cjs', 'package.json'].map(file => 'dist/git-there/' + file),
  ...['index.js', 'pre.js', 'markdown.css', 'highlight.css', 'preview-dark.svg', 'preview-light.svg'].map(file =>
    'dist/markdown/media/' + file),
  ...['ipynb', 'notebook-renderers'].flatMap(name =>
    ['package.json', 'package.nls.json'].map(file => 'dist/notebooks/' + name + '/' + file)),
  'dist/notebooks/ipynb/dist/ipynbMain.node.js', 'dist/notebooks/ipynb/dist/notebookSerializerWorker.js',
  'dist/notebooks/notebook-renderers/renderer-out/index.js',
  ...searchFiles,
  'src/text-encoding.mjs',
  'builtin/language.cjs', 'builtin/paths.mjs', 'builtin/worker.mjs', 'builtin/custom-data.cjs',
  ...['json', 'css', 'html'].flatMap(name =>
    ['extension.cjs', 'package.json'].map(file => 'builtin/' + name + '/' + file)),
  ...['json', 'css', 'html', 'markdown'].map(name => 'builtin/' + name + '/service.mjs'),
  'builtin/css/settings.cjs', 'builtin/css/worker.mjs',
  ...['embedded.mjs', 'format.mjs', 'javascript.mjs', 'legend.cjs', 'regions.mjs'].map(file => 'builtin/html/' + file),
  ...['associations', 'cache', 'downloads', 'status', 'trusted'].map(name => 'builtin/json/' + name + '.cjs'),
];

// The build fills these with extensions, schemas, file icons and shell scripts of VS Code.
export const hostFolders = ['dist/extensions', 'dist/markdown/markdown-editor-out', 'dist/schemas', 'dist/icons', 'dist/terminal', 'dist/typescript/schemas'];
// What must be there for the file icons.
export const iconFiles = ['theme-seti/package.json', 'theme-seti/icons/vs-seti-icon-theme.json', 'theme-seti/icons/seti.woff',
  'theme-defaults/package.json', 'theme-modern-icons/package.json'].map(file => 'dist/icons/' + file);

export const licenses = {
  'LICENSE': 'LICENSE.txt',
  'host/CODE-OSS-LICENSE.txt': 'CODE-OSS-LICENSE.txt',
  'host/dist/Code-OSS-ThirdPartyNotices.txt': 'Code-OSS-ThirdPartyNotices.txt',
  'assets/codicons/LICENSE': 'Codicons-LICENSE.txt',
  'assets/codicons/LICENSE-CODE': 'Codicons-LICENSE-CODE.txt',
};

export function copyAsset(source, destination) {
  const info = lstatSync(source);
  if (!info.isFile() || !info.size) throw new Error('Expected a regular nonempty file at ' + source);
  mkdirSync(dirname(destination), { recursive: true });
  copyFileSync(source, destination, constants.COPYFILE_EXCL);
}

function copyFolder(source, destination) {
  const entries = readdirSync(source, { withFileTypes: true });
  if (!entries.length) throw new Error('Expected files in ' + source);
  for (const { name } of entries) {
    const from = join(source, name), to = join(destination, name);
    if (lstatSync(from).isDirectory()) copyFolder(from, to);
    else copyAsset(from, to);
  }
}

export function checkHost(host) {
  const header = readFileSync(join(host, 'dist/host.mjs'), 'utf8').split(/\r?\n/, 1)[0];
  if (header !== '/* Includes Code - OSS ' + codeOSS) {
    throw new Error('Rebuild the extension host for the pinned Code - OSS ' + codeOSS);
  }
  const pkg = JSON.parse(readFileSync(join(host, 'package.json'), 'utf8'));
  const lock = JSON.parse(readFileSync(join(host, 'package-lock.json'), 'utf8'));
  if (pkg.name !== 'gpui-extension-host' || pkg.version !== lock.version || pkg.version !== lock.packages[''].version) {
    throw new Error('Extension host package and lockfile versions differ.');
  }
  return pkg;
}

// The search program is for extensions, so it is where they look for that of VS Code.
export function stageResources(repo, resources, nodeLicense, search, arch = process.arch, platform = process.platform) {
  const host = join(resources, 'host');
  for (const file of searchPrograms(platform, arch)) copyAsset(search, join(host, file));
  for (const file of hostFiles) copyAsset(join(repo, 'host', file), join(host, file));
  for (const folder of hostFolders) copyFolder(join(repo, 'host', folder), join(host, folder));
  const notices = join(resources, 'Notices');
  for (const [source, license] of Object.entries(licenses)) {
    copyAsset(join(repo, source), join(notices, license));
  }
  copyAsset(nodeLicense, join(notices, 'Node-LICENSE.txt'));
  return checkHost(host);
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
  stageResources(resolve(import.meta.dirname, '..'), process.argv[2], process.argv[3], process.argv[4]);
}
