// Bundle VS Code's own JavaScript and TypeScript extension from the archive
// of the extension host. It runs the tsserver of the shipped compiler.
import { build } from 'esbuild';
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { root as top, sha256, source } from './code-oss.mjs';
import { unpack } from './unpack.mjs';

const name = '/extensions/typescript-language-features';
const output = 'dist/typescript';
// VS Code offers it in the scripts of pages, and so does the app's own HTML extension.
const jquery = '/extensions/html-language-features/server/lib/jquery.d.ts';

// Nothing is reported, and there are no experiments to ask a server about.
export const quiet = {
  '@vscode/extension-telemetry': `export default class {
    sendTelemetryEvent() {}
    sendTelemetryErrorEvent() {}
    dispose() {}
  }`,
  'vscode-tas-client': `export const TargetPopulation = {};
export const getExperimentationService = () => ({
  initialFetch: Promise.resolve(), getTreatmentVariableAsync: async () => undefined,
});`,
  // Only the version for the web shares memory with its server.
  '@vscode/sync-api-common/lib/common/messageCancellation': 'export class Cancellation {}',
  // Versions of TypeScript are only checked and compared without their tag.
  semver: `const parts = text => /^[v=\\s]*(\\d+)\\.(\\d+)\\.(\\d+)(?:-[\\w.-]+)?(?:\\+[\\w.-]+)?$/.exec(text?.trim() ?? '');
export const valid = text => parts(text)?.[0].replace(/^[v=\\s]+/, '').replace(/\\+.*/, '') ?? null;
const compare = (a, b) => {
  const [left, right] = [parts(a), parts(b)];
  for (const i of [1, 2, 3]) if (left[i] !== right[i]) return left[i] - right[i];
  return 0;
};
export const eq = (a, b) => compare(a, b) === 0;
export const gte = (a, b) => compare(a, b) >= 0;`,
};

const changes = {
  'tsServer/versionProvider.electron.ts': [
    // The compiler is next to the folder of the bundles.
    ["['..', 'node_modules']", "['..', '..', 'node_modules']"],
  ],
  // The folder of a session's logs is only created for the first one.
  'tsServer/logDirectoryProvider.electron.ts': [['fs.mkdirSync(path)', 'fs.mkdirSync(path, { recursive: true })']],
  // Types are only downloaded for someone who turned that on.
  'configuration/configuration.ts': [
    ["('typescript.disableAutomaticTypeAcquisition', false)", "('typescript.disableAutomaticTypeAcquisition', true)"],
  ],
  // A path without a root leads into the workspace, also in the settings of a
  // person. The code there only runs after the question.
  'configuration/configuration.electron.ts': [
    ['protected readGlobalTsdk(', `protected readGlobalTsdk(configuration: vscode.WorkspaceConfiguration): string | null {
		const tsdk = this.readUserTsdk(configuration);
		return tsdk && path.isAbsolute(tsdk) ? tsdk : null;
	}

	private readUserTsdk(`],
    ['protected readLocalTsdk(', `protected readLocalTsdk(configuration: vscode.WorkspaceConfiguration): string | null {
		const tsdk = this.readUserTsdk(configuration);
		return this.readWorkspaceTsdk(configuration) ?? (tsdk && !path.isAbsolute(tsdk) ? tsdk : null);
	}

	private readWorkspaceTsdk(`],
  ],
  // A document that an extension opens gets a tab here. The server only
  // needs the text of a moved file until it has answered.
  'languageFeatures/updatePathsOnRename.ts': [
    ['const document = await vscode.workspace.openTextDocument(jsTsFileThatIsBeingMoved);',
      'const document = opened(jsTsFileThatIsBeingMoved) ?? await unopened(jsTsFileThatIsBeingMoved);'],
    ['resourcesBeingRenamed.push(newUri);\n\t\t\t\t}', `resourcesBeingRenamed.push(newUri);
				}
				const current = opened(document.uri);
				if (current !== document) {
					this.client.bufferSyncSupport.closeResource(document.uri);
					if (current) this.client.bufferSyncSupport.openTextDocument(current);
				}`],
    ['export function register(', `const opened = (uri: vscode.Uri) => vscode.workspace.textDocuments.find(document => document.uri.toString() === uri.toString());

async function unopened(uri: vscode.Uri) {
	const text = new TextDecoder().decode(await vscode.workspace.fs.readFile(uri));
	const languageId = (/tsx?$/i.test(uri.path) ? 'typescript' : 'javascript') + (/x$/i.test(uri.path) ? 'react' : '');
	return { uri, languageId, getText: () => text, lineCount: text.split('\\n').length } as vscode.TextDocument;
}

export function register(`],
  ],
};

const named = text => text.replaceAll('VS Code', 'Code GPUI');

// Code - OSS declares these in its extensions for grammars.
const languages = [
  { id: 'javascript', extensions: ['.js', '.cjs', '.mjs'] },
  { id: 'javascriptreact', extensions: ['.jsx'] },
  { id: 'typescript', extensions: ['.ts', '.cts', '.mts'] },
  { id: 'typescriptreact', extensions: ['.tsx'] },
];

/** The text of a file of the extension, with what differs here. */
export function read(path) {
  const file = path.replaceAll('\\', '/').split('/typescript-language-features/src/')[1];
  let contents = readFileSync(path, 'utf8').replace(/l10n\.t\(.*/g, named);
  for (const [before, after] of changes[file] ?? []) {
    if (contents.split(before).length !== 2) throw new Error('Review the upstream TypeScript adapter for ' + before);
    contents = contents.replace(before, () => after);
  }
  return { file, contents };
}

export async function buildTypeScript(license) {
  const root = source + name;
  const marker = root + '/.extracted-' + sha256;
  if (!existsSync(marker)) {
    unpack([top + name]);
    writeFileSync(marker, '');
  }
  if (!existsSync(source + jquery)) unpack([top + jquery]);
  const { scripts, dependencies, devDependencies, browser, repository, bugs, aiKey, ...manifest } =
    JSON.parse(readFileSync(root + '/package.json', 'utf8'));
  const { contributes } = manifest;
  contributes.languages = languages;
  // The server for the web, and one that is an extension of its own.
  const absent = /\.tsserver\.web\.|tsgo/i;
  contributes.commands = contributes.commands.filter(({ command }) => !absent.test(command));
  contributes.menus.commandPalette = contributes.menus.commandPalette.filter(({ command }) => !absent.test(command));
  manifest.activationEvents = manifest.activationEvents.filter(event => !event.startsWith('onWalkthrough:'));
  for (const { properties } of contributes.configuration) {
    for (const [key, schema] of Object.entries(properties)) {
      if (absent.test(key)) delete properties[key];
      if (key === 'js/ts.tsserver.automaticTypeAcquisition.enabled') schema.default = false;
      if (key === 'typescript.disableAutomaticTypeAcquisition') schema.default = true;
    }
  }
  mkdirSync(output, { recursive: true });
  cpSync(root + '/schemas', output + '/schemas', { recursive: true });
  copyFileSync(source + jquery, output + '/jquery.d.ts');
  writeFileSync(output + '/package.json', JSON.stringify({ ...manifest, main: './extension.cjs' }));
  writeFileSync(output + '/package.nls.json', named(readFileSync(root + '/package.nls.json', 'utf8')));
  const applied = new Set();
  await build({
    entryPoints: [root + '/src/extension.ts'],
    outfile: output + '/extension.cjs',
    platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], tsconfigRaw: {}, bundle: true,
    // jsonc-parser's UMD entry resolves AMD modules dynamically.
    mainFields: ['module', 'main'],
    banner: { js: '/* Code - OSS TypeScript and JavaScript language features\n' + license + '\n*/' },
    plugins: [{
      name: 'native-typescript',
      setup(context) {
        const packages = new RegExp('^(' + Object.keys(quiet).join('|') + ')$');
        context.onResolve({ filter: packages }, ({ path }) => ({ path, namespace: 'quiet' }));
        context.onLoad({ filter: /./, namespace: 'quiet' }, ({ path }) => ({ contents: quiet[path], loader: 'js' }));
        context.onLoad({ filter: /[\\/]typescript-language-features[\\/]src[\\/].*\.ts$/ }, ({ path }) => {
          const { file, contents } = read(path);
          applied.add(file);
          return { contents, loader: 'ts' };
        });
      },
    }],
  });
  const missed = Object.keys(changes).filter(file => !applied.has(file));
  if (missed.length) throw new Error('Review the upstream TypeScript files ' + missed.join(', '));
  return resolve(output);
}
