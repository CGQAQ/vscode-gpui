// Bundle the small extensions that come with VS Code from the same verified
// archive as the extension host. Their code stays as it is, and the ordinary
// loader runs them. A new one needs a line here.
import { build } from 'esbuild';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { buildPages } from './build-diagrams.mjs';
import { root, sha256, source } from './code-oss.mjs';
import { unpack } from './unpack.mjs';

const output = 'dist/extensions';

/**
 * The entry point of each extension, and the files that its manifest names.
 * `packages` are stand-ins that only this extension gets, and `changes`
 * are texts to replace, by the end of the path of a file. `pages` builds the
 * scripts that run in pages.
 */
export const extensions = {
  'configuration-editing': { main: 'src/configurationEditingMain.ts', files: ['images/icon.png', 'schemas'], changes: {
    // Those of the app are no recommendations either.
    'extensionsProposals.ts': [["e.id.startsWith('vscode.')", "e.id.startsWith('vscode.') || e.packageJSON.isBuiltin"]],
  } },
  'debug-auto-launch': { main: 'src/extension.ts', files: ['media/icon.png'], changes: {
    // The debugger of this project does the same.
    'extension.ts': [["\t\tvscode.extensions.getExtension('ms-vscode.js-debug')?.extensionPath;", "\t\tvscode.extensions.getExtension('ms-vscode.js-debug')?.extensionPath ||\n\t\tvscode.extensions.getExtension('gpui.javascript-debug')?.extensionPath;"]],
  } },
  'debug-server-ready': { main: 'src/extension.ts', files: ['media/icon.png'] },
  'extension-editing': { main: 'src/extensionEditingMain.ts', files: ['images/icon.png'] },
  'git-base': { main: 'src/extension.ts', files: ['languages', 'syntaxes', 'resources/icons/git.png'] },
  grunt: { main: 'src/main.ts', files: ['images/grunt.png'] },
  gulp: { main: 'src/main.ts', files: ['images/gulp.png'] },
  jake: { main: 'src/main.ts', files: ['images/cowboy_hat.png'] },
  // The library that VS Code has for formulas isn't here. The coloring comes from `build-textmate.mjs`.
  'markdown-math': { main: resolve('extensions/markdown-math/extension.mjs'), files: ['icon.png'], own: ['math.css'],
    describe: ({ contributes: { configuration }, ...rest }) => ({ ...rest, contributes: { configuration, 'markdown.markdownItPlugins': true, 'markdown.previewStyles': ['./math.css'] } }) },
  // The drawings are those of this project. Chat, notebooks and the editor for Markdown with pages don't need it here.
  'mermaid-markdown-features': { main: 'src/extension.ts', files: [], own: ['icon.png'], pages: buildPages,
    packages: { mermaid: 'mermaid.mjs', '@mermaid-js/layout-tidy-tree': 'mermaid-parts.mjs', '@mermaid-js/mermaid-zenuml': 'mermaid-parts.mjs', '@iconify-json/logos': 'mermaid-parts.mjs', '@iconify-json/mdi': 'mermaid-parts.mjs' },
    describe: ({ enabledApiProposals, contributes: { chatOutputRenderers, languageModelTools, notebookRenderer, 'markdown.codeBlockEditorProviders': editors, ...contributes }, ...rest }) => ({ ...rest, icon: 'icon.png', contributes }),
    changes: { 'extension.ts': [
      ["import { registerChatSupport } from './chatOutputRenderer';\n", ''],
      ["import { MermaidCodeBlockEditorProvider, mermaidCodeBlockEditorProviderId } from './markdownEditor/mermaidCodeBlockEditorProvider';\n", ''],
      ['\tconst codeBlockEditorProvider = new MermaidCodeBlockEditorProvider(context.extensionUri);\n\tcontext.subscriptions.push(codeBlockEditorProvider);\n', ''],
      ['\t// Register chat support\n\tcontext.subscriptions.push(registerChatSupport(context, webviewManager, editorManager));\n', `	context.subscriptions.push(vscode.commands.registerCommand('_mermaid-markdown.openInEditor', (ctx?: MermaidCommandContext) => {
		const known = ctx?.mermaidWebviewId ? webviewManager.getWebview(ctx.mermaidWebviewId) : webviewManager.activeWebview;
		const source = ctx?.mermaidSource ?? known?.mermaidSource;
		if (source) editorManager.openPreview(source, ctx?.title ?? known?.title);
	}));
`],
      ['\t\tmarkdownCodeBlockEditors: {\n\t\t\tapiV1: {\n\t\t\t\tgetProvider: (id: string) => id === mermaidCodeBlockEditorProviderId ? codeBlockEditorProvider : undefined,\n\t\t\t},\n\t\t},\n', ''],
    ] } },
  'merge-conflict': { main: 'src/mergeConflictMain.ts', files: ['media/icon.png'] },
  npm: { main: 'src/npmMain.ts', files: ['images/npm_icon.png'], packages: { child_process: 'npm-process.mjs' } },
  'php-language-features': { main: 'src/phpMain.ts', files: ['icons/logo.png'] },
  'references-view': { main: 'src/extension.ts', files: ['media/icon.png'] },
  'search-result': { main: 'src/extension.ts', files: ['images/icon.png', 'syntaxes/searchResult.tmLanguage.json'] },
  'simple-browser': { main: 'src/extension.ts', files: ['media/icon.png'] },
  // Only the commands that VS Code describes itself, not those from Fig.
  'terminal-suggest': { main: 'src/terminalSuggestMain.ts', files: ['media/icon.png', 'ThirdPartyNotices.txt'],
    plugins: [leaveOut(/^\.\/upstreamSpecs$/)], changes: {
      // Git for Windows doesn't put Bash on the path. The extension waits
      // forever for the aliases of a shell that it can't start.
      'shell/common.ts': [['const child = spawn(command, args, options);\n\t\tlet stdout',
        'const child = spawn(command, args, options);\n\t\tchild.on(\'error\', reject);\n\t\tlet stdout']],
      'terminalSuggestMain.ts': [
        // Without an id it would ask the shell for its commands at every key.
        ['const machineId = await vscode.env.machineId;', 'const machineId = await vscode.env.machineId || \'local\';'],
        // Nor does it help to ask again soon when that did not work.
        ['\t\t\t\tconsole.error(\'Error fetching builtin commands:\', error);\n\t\t\t}\n',
          '\t\t\t\tconsole.error(\'Error fetching builtin commands:\', error);\n\t\t\t}\n\t\t\tcachedGlobals.set(cacheKey, { commands: [], existingCommands: existingCommands ? Array.from(existingCommands) : undefined, timestamp: Date.now() - CACHE_MAX_AGE_MS + 600_000 });\n'],
        ['execShellType = TerminalShellType.Bash; // Git Bash is a bash shell', 'execShellType = gitBash() as TerminalShellType;'],
        ['async function fetchAndCacheShellGlobals(', `// \`bash\` on the path of Windows is the one of WSL, if there is one.
function gitBash(): string {
	const fs = require('node:fs'), { join } = require('node:path');
	for (const dir of (process.env.PATH ?? '').split(';')) {
		const bash = join(dir, '..', 'bin', 'bash.exe');
		if (dir && fs.existsSync(join(dir, 'git.exe')) && fs.existsSync(bash)) {
			return bash;
		}
	}
	return TerminalShellType.Bash;
}

async function fetchAndCacheShellGlobals(`],
      ],
    } },
};

/** Those of this project. Their files are in `extensions`. */
const own = {
  'javascript-debug': { files: ['package.json', 'bootloader.cjs'] },
  'javascript-profiles': { files: ['package.json', 'view.css'], threads: ['reader'], pages: ['view'] },
};

// Packages that are not in node_modules. Each file has what the extensions use.
export const standIns = {
  '@vscode/extension-telemetry': 'telemetry.mjs',
  '@vscode/internal-github': 'internal-github.mjs',
  'find-up': 'find-up.mjs',
  'find-yarn-workspace-root': 'find-yarn-workspace-root.cjs',
  minimatch: 'minimatch.mjs',
  parse5: 'parse5.mjs',
  'request-light': 'request-light.mjs',
  which: 'which.mjs',
  'which-pm': 'which-pm.mjs',
};

function leaveOut(filter) {
  return { name: 'leave-out', setup(context) {
    context.onResolve({ filter }, ({ path }) => ({ path, namespace: 'left-out' }));
    context.onLoad({ filter: /./, namespace: 'left-out' }, () => ({ contents: 'export {};', loader: 'js' }));
  } };
}

/** The text of a file of an extension, with what differs here. */
export function read(path, changes = {}) {
  let contents = readFileSync(path, 'utf8');
  const name = Object.keys(changes).find(name => path.replaceAll('\\', '/').endsWith('/src/' + name));
  for (const [old, text] of changes[name] ?? []) {
    if (contents.split(old).length !== 2) throw new Error(`Review ${name}, which changed: ${old}`);
    contents = contents.replace(old, () => text);
  }
  return contents;
}

export function change(changes) {
  return { name: 'change', setup(context) {
    context.onLoad({ filter: /\.ts$/ }, ({ path }) => ({ loader: 'ts', contents: read(path, changes) }));
  } };
}

function manifest(dir) {
  const { scripts, dependencies, devDependencies, browser, repository, bugs, aiKey, ...rest } =
    JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
  return { ...rest, main: './extension.cjs' };
}

function extract() {
  const names = Object.keys(extensions).filter(name => !existsSync(join(source, `.extracted-${name}-${sha256}`)));
  if (!names.length) return;
  unpack(names.map(name => `${root}/extensions/${name}`));
  for (const name of names) writeFileSync(join(source, `.extracted-${name}-${sha256}`), '');
}

export async function buildExtensions(license) {
  extract();
  mkdirSync(output, { recursive: true });
  for (const name of readdirSync(output)) {
    if (!Object.hasOwn(extensions, name) && !Object.hasOwn(own, name)) rmSync(join(output, name), { recursive: true });
  }
  await Promise.all(Object.entries(own).map(async ([name, { files, threads = [], pages = [] }]) => {
    const target = join(output, name), from = join('extensions', name);
    for (const file of files) cpSync(join(from, file), join(target, file));
    const common = { bundle: true, logLevel: 'warning' };
    await Promise.all([
      ...['extension', ...threads].map(part => build({
        ...common, entryPoints: [join(from, part + '.mjs')], outfile: join(target, part + '.cjs'),
        platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], define: { 'import.meta.dirname': '__dirname' },
      })),
      ...pages.map(part => build({ ...common, entryPoints: [join(from, part + '.mjs')], outfile: join(target, part + '.js'), format: 'iife', target: 'chrome120' })),
    ]);
  }));
  await Promise.all(Object.entries(extensions).map(async ([name, { main, files, own = [], describe = about => about, packages, plugins = [], changes, pages }]) => {
    const dir = join(source, 'extensions', name), target = join(output, name);
    const description = manifest(dir);
    if (description.publisher !== 'vscode' || description.name !== name) throw new Error('Review the manifest of ' + name);
    mkdirSync(target, { recursive: true });
    writeFileSync(join(target, 'package.json'), JSON.stringify(describe(description)));
    for (const file of ['package.nls.json', ...files]) cpSync(join(dir, file), join(target, file), { recursive: true });
    for (const file of own) cpSync(join('extensions', name, file), join(target, file));
    const alias = Object.fromEntries(Object.entries({ ...standIns, ...packages }).map(([id, file]) => [id, resolve('stand-ins', file)]));
    await pages?.(dir, target, { alias, license });
    await build({
      entryPoints: [resolve(dir, main)], outfile: join(target, 'extension.cjs'),
      platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], bundle: true,
      tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
      // jsonc-parser's UMD entry resolves AMD modules dynamically.
      mainFields: ['module', 'main'], logLevel: 'warning',
      banner: { js: `/* Code - OSS ${name}\n${license}\n*/` },
      plugins: changes ? [...plugins, change(changes)] : plugins,
      alias,
    });
  }));
}
