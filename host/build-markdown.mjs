// Bundle VS Code's own Markdown extension from the archive of the extension
// host: its previews, its commands and the scripts and styles of its page.
// The folder markdown has the language features and stands in for libraries that
// aren't shipped here.
import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { archive, root as top, sha256, source } from './code-oss.mjs';

const name = '/extensions/markdown-language-features';
const output = 'dist/markdown';
const own = file => resolve('markdown', file);

const alias = {
  vs: resolve(source, 'src/vs'),
  'highlight.js': own('highlight.mjs'),
  'lodash.throttle': own('throttle.cjs'),
  morphdom: own('morph.mjs'),
  yaml: own('yaml.mjs'),
  'vscode-languageclient': 'vscode-languageserver-protocol',
};

// The Markdown editor and its rich links need libraries that the archive
// only names. Everything that belongs to them stays out of the manifest.
const editor = 'vscode.markdown.editor';
const editorSettings = /^markdown\.(?:editor\.(?:highlightActiveBlock|zoom|initialMode|renderWhitespace|quickSuggestions)|experimental\.)/;
const editorCommand = id => id.startsWith('markdown.editor.') && !/\.insert(?:Link|Image)FromWorkspace$/.test(id);

// Without a language server there is no trace of one. The others wait for
// their features.
const missing = /^markdown\.(?:trace\.server|server\.log|editor\.(?:drop|filePaste|pasteUrl|updateLinks)|updateLinks|copyFiles|occurrences)/;
const missingCommand = /^(?:_markdown\.(?:copyImage|openImage|openFrontMatterSettings)|markdown\.(?:findAllFileReferences|editor\.insert\w+))$/;

// Code - OSS declares these in its extension for the grammar.
const languages = [{
  id: 'markdown', aliases: ['Markdown', 'markdown'],
  extensions: ['.md', '.mkd', '.mkdn', '.mdwn', '.mdown', '.markdown', '.markdn', '.mdtxt', '.mdtext', '.litcoffee',
    '.ron', '.ronn', '.workbook', '.mdx'],
}];

function manifest(root) {
  const { scripts, dependencies, devDependencies, browser, aiKey, icon, contributes, activationEvents, ...rest } =
    JSON.parse(readFileSync(root + '/package.json', 'utf8'));
  const known = items => items.filter(({ command }) => !editorCommand(command) && !missingCommand.test(command));
  const settings = [contributes.configuration].flat().map(group => ({
    ...group, properties: Object.fromEntries(Object.entries(group.properties).filter(([key]) => !editorSettings.test(key) && !missing.test(key))),
  })).filter(group => Object.keys(group.properties).length);
  return {
    ...rest, main: './extension.cjs',
    // Symbols of the workspace come from a provider of this extension.
    activationEvents: [...activationEvents, 'onCommand:workbench.action.showAllSymbols'],
    contributes: {
      languages,
      commands: known(contributes.commands),
      menus: Object.fromEntries(Object.entries(contributes.menus).map(([id, items]) => [id, known(items)])),
      keybindings: known(contributes.keybindings),
      configuration: settings,
      configurationDefaults: contributes.configurationDefaults,
      customEditors: contributes.customEditors.filter(item => item.viewType !== editor),
      'markdown.previewStyles': contributes['markdown.previewStyles'],
      'markdown.previewScripts': contributes['markdown.previewScripts'],
    },
  };
}

export async function buildMarkdown(tar, license) {
  const root = source + name;
  const marker = root + '/.extracted-' + sha256;
  if (!existsSync(marker)) {
    execFileSync('tar', ['xzf', archive, ...tar, '-C', '.cache', top + name], { stdio: 'inherit' });
    writeFileSync(marker, '');
  }
  mkdirSync(output + '/media', { recursive: true });
  writeFileSync(output + '/package.json', JSON.stringify(manifest(root)));
  cpSync(root + '/package.nls.json', output + '/package.nls.json');
  for (const file of ['markdown.css', 'highlight.css', 'preview-dark.svg', 'preview-light.svg']) {
    cpSync(root + '/media/' + file, output + '/media/' + file);
  }
  const banner = { js: '/* Code - OSS Markdown\n' + license + '\n*/' };
  await build({
    entryPoints: [own('extension.mjs')],
    outfile: output + '/extension.cjs',
    platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], tsconfigRaw: {}, bundle: true,
    // jsonc-parser's UMD entry resolves AMD modules dynamically.
    mainFields: ['module', 'main'],
    alias: { ...alias, upstream: resolve(root, 'src') },
    banner,
    plugins: [{
      name: 'native-markdown',
      setup(context) {
        // Only the Markdown editor shows other editors for code blocks.
        context.onResolve({ filter: /\/markdownEditorProtocol$/ }, () => ({ path: 'protocol', namespace: 'quiet' }));
        context.onLoad({ filter: /./, namespace: 'quiet' }, () => ({
          contents: 'export const codeBlockEditorPresentation = { safeParse: () => ({ success: false }) };', loader: 'js',
        }));
      },
    }],
  });
  await build({
    entryPoints: [root + '/preview-src/index.ts', root + '/preview-src/pre.ts'],
    outdir: output + '/media',
    platform: 'browser', format: 'esm', target: 'es2024', tsconfigRaw: {}, bundle: true, minify: true,
    alias, banner,
  });
}
