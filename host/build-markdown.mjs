// Bundle VS Code's own Markdown extension from the archive of the extension
// host: its previews, its editor, its commands and what runs in its pages.
// The folder markdown has the language features and stands in for libraries that
// aren't shipped here.
import { build } from 'esbuild';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { root as top, sha256, source } from './code-oss.mjs';
import { unpack } from './unpack.mjs';

const name = '/extensions/markdown-language-features';
const output = 'dist/markdown';
const editorOutput = output + '/markdown-editor-out';
const own = file => resolve('markdown', file);
// The base of its settings for TypeScript is outside of what the archive gives.
const logLevel = 'error';

export const alias = {
  vs: resolve(source, 'src/vs'),
  'highlight.js': own('highlight.mjs'),
  'lodash.throttle': own('throttle.cjs'),
  morphdom: own('morph.mjs'),
  yaml: own('yaml.mjs'),
  'vscode-languageclient': 'vscode-languageserver-protocol',
};

// Without a language server there is no trace of one.
const missing = /^markdown\.(?:trace\.server|server\.log)/;

// Code - OSS declares these in its extension for the grammar.
const languages = [{
  id: 'markdown', aliases: ['Markdown', 'markdown'],
  extensions: ['.md', '.mkd', '.mkdn', '.mdwn', '.mdown', '.markdown', '.markdn', '.mdtxt', '.mdtext', '.litcoffee',
    '.ron', '.ronn', '.workbook', '.mdx'],
}];

function manifest(root) {
  const { scripts, dependencies, devDependencies, browser, aiKey, icon, contributes, activationEvents, ...rest } =
    JSON.parse(readFileSync(root + '/package.json', 'utf8'));
  const settings = [contributes.configuration].flat().map(group => ({
    ...group, properties: Object.fromEntries(Object.entries(group.properties).filter(([key]) => !missing.test(key))),
  })).filter(group => Object.keys(group.properties).length);
  return {
    ...rest, main: './extension.cjs',
    // Symbols of the workspace come from a provider of this extension.
    activationEvents: [...activationEvents, 'onCommand:workbench.action.showAllSymbols'],
    contributes: {
      languages,
      commands: contributes.commands,
      menus: contributes.menus,
      keybindings: contributes.keybindings,
      configuration: settings,
      configurationDefaults: contributes.configurationDefaults,
      customEditors: contributes.customEditors,
      linkPresentationProviders: contributes.linkPresentationProviders,
      'markdown.previewStyles': contributes['markdown.previewStyles'],
      'markdown.previewScripts': contributes['markdown.previewScripts'],
    },
  };
}

/** Replace texts of a file that are there exactly once. */
function replaced(path, changes) {
  let text = readFileSync(path, 'utf8');
  for (const [old, now] of changes) {
    if (text.split(old).length !== 2) throw new Error(`Review ${path}, which changed: ${old}`);
    text = text.replace(old, () => now);
  }
  return text;
}

// In VS Code the window has the keys first and sends most of them back as
// commands. Here the page has them first, so it does everything itself. It
// can't read the clipboard, but gets what is pasted.
const pageChanges = {
  'editor.ts': [['\t\t\tkeyboardProfile: vscodeLocalKeyboardProfile,\n\t\t\tforwardedKeyboardProfile: vscodeHostKeyboardProfile,\n', '']],
  'index.js': [
    ['if (f.preventDefault(), f.stopPropagation(), this._paste) {\n              this._paste(e, f.shiftKey);\n              break;\n            }\n            this._clipboard.readText().then((g) => {\n              g && e.insertText(g, f.shiftKey);\n            });\n            break;',
      'this._plain = f.shiftKey, f.stopPropagation();\n            break;'],
    ['t && r(!0), this._paste ? this._paste(e, !1, m) : m.text && e.insertText(m.text);', 't && r(!0);\n      const plain = !!this._plain;\n      this._plain = !1, this._paste ? this._paste(e, plain, m) : m.text && e.insertText(m.text, plain);'],
    ['    case "v":\n      n.preventDefault(), n.stopPropagation(), t.readText().then((s) => {\n        s.length > 0 && _o(e, s);\n      });\n', '    case "v":\n      n.stopPropagation();\n'],
  ],
};

/** The licenses of all packages in these bundles, which don't come along as folders. */
function licenses(bundles, mit) {
  const folders = new Set();
  for (const input of bundles.flatMap(({ metafile }) => Object.keys(metafile.inputs))) {
    const [folder] = input.replaceAll('\\', '/').match(/^.*\/node_modules\/(?:@[^/]+\/)?[^/]+/) ?? [];
    if (folder) folders.add(resolve(folder));
  }
  const texts = [...folders].map(folder => {
    const { name, version, license, licenses, author } = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'));
    const file = readdirSync(folder).find(file => /^licen[sc]e/i.test(file));
    const holder = name.startsWith('@vscode/') ? 'Microsoft Corporation' : author;
    if (!file && ((license ?? licenses?.[0].type) !== 'MIT' || !holder)) throw new Error('Find the license of ' + name);
    const text = file ? readFileSync(join(folder, file), 'utf8').trim() : mit.replace(/Copyright .*/, () => 'Copyright (c) ' + holder);
    return `${name} ${version}\n\n${text}\n`;
  });
  return texts.sort().join('\n' + '-'.repeat(40) + '\n\n');
}

/** The page of a frame that shows how many tasks of a list are done, with its script in it. */
async function taskProgress(path) {
  const { outputFiles: [script] } = await build({
    entryPoints: [join(dirname(path), 'taskProgressGuest.ts')], write: false,
    platform: 'browser', format: 'iife', target: 'es2024', tsconfigRaw: {}, bundle: true, minify: true, logLevel,
  });
  const name = '<script src="./taskProgressGuest.ts"></script>';
  return replaced(path, [[name, '<script>' + script.text.replace(/<\/script/gi, '<\\/script') + '</script>']]);
}

async function buildEditor(root, banner) {
  const sources = root + '/markdown-editor-src';
  rmSync(editorOutput, { recursive: true, force: true });
  return build({
    entryPoints: { editor: own('editor-page.mjs') }, outdir: editorOutput, metafile: true, logLevel,
    platform: 'browser', format: 'esm', target: 'es2024', tsconfigRaw: {}, bundle: true, minify: true, splitting: true,
    chunkNames: '[name]-[hash]', assetNames: '[name]-[hash]', external: ['node:fs/promises'], legalComments: 'none',
    loader: Object.fromEntries(['.woff', '.woff2', '.ttf', '.eot', '.svg'].map(type => [type, 'file'])),
    alias: { upstream: resolve(sources) }, banner: { ...banner, css: banner.js },
    plugins: [{
      name: 'native-markdown-editor',
      setup(context) {
        context.onLoad({ filter: /[\\/]markdown-editor-src[\\/]editor\.ts$/ }, ({ path }) => ({ contents: replaced(path, pageChanges['editor.ts']), loader: 'ts' }));
        context.onLoad({ filter: /[\\/]@vscode[\\/]markdown-editor[\\/]dist[\\/]index\.js$/ }, ({ path }) => ({ contents: replaced(path, pageChanges['index.js']), loader: 'js' }));
        // Every browser here reads the smallest of the three files of each font.
        context.onLoad({ filter: /[\\/]katex\.min\.css$/ }, ({ path }) => ({ contents: readFileSync(path, 'utf8').replace(/,url\([^)]*\.(?:woff|ttf)\) format\("[a-z]+"\)/g, ''), loader: 'css' }));
        context.onLoad({ filter: /[\\/]taskProgress\.html$/ }, async ({ path }) => ({ contents: 'export default ' + JSON.stringify(await taskProgress(path)), loader: 'js' }));
      },
    }],
  });
}

export async function buildMarkdown(license) {
  const root = source + name;
  const marker = root + '/.extracted-' + sha256;
  if (!existsSync(marker)) {
    unpack([top + name]);
    writeFileSync(marker, '');
  }
  mkdirSync(output + '/media', { recursive: true });
  writeFileSync(output + '/package.json', JSON.stringify(manifest(root)));
  cpSync(root + '/package.nls.json', output + '/package.nls.json');
  for (const file of ['markdown.css', 'highlight.css', 'preview-dark.svg', 'preview-light.svg']) {
    cpSync(root + '/media/' + file, output + '/media/' + file);
  }
  const banner = { js: '/* Code - OSS Markdown\n' + license + '\n*/' };
  const extension = await build({
    entryPoints: [own('extension.mjs')],
    outfile: output + '/extension.cjs',
    platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], tsconfigRaw: {}, bundle: true,
    // jsonc-parser's UMD entry resolves AMD modules dynamically.
    mainFields: ['module', 'main'],
    alias: { ...alias, upstream: resolve(root, 'src') },
    // Libraries look for one to find out that they are in a browser. Hosts report extensions that do.
    define: { navigator: 'undefined' },
    banner, metafile: true, logLevel,
  });
  const page = await buildEditor(root, banner);
  writeFileSync(editorOutput + '/ThirdPartyNotices.txt', licenses([extension, page], license));
  await build({
    entryPoints: [root + '/preview-src/index.ts', root + '/preview-src/pre.ts'],
    outdir: output + '/media',
    platform: 'browser', format: 'esm', target: 'es2024', tsconfigRaw: {}, bundle: true, minify: true,
    alias, banner,
  });
}
