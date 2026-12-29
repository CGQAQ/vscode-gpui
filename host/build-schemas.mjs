// The schemas of VS Code's own files: settings, tasks, manifests, themes and
// languages of extensions. They are made where VS Code makes them, by loading
// the modules that declare them. This is done again when something changed.
import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { root, sha256, source } from './code-oss.mjs';
import { unpack } from './unpack.mjs';
import { useWords } from './build-words.mjs';

const extensions = 'workbench/services/extensions/common/extensionsRegistry';
// Every module here adds a part of "contributes" or a file of its own.
const modules = [
  extensions,
  'workbench/api/browser/statusBarExtensionPoint',
  'workbench/api/browser/viewsExtensionPoint',
  'workbench/api/common/configurationExtensionPoint',
  'workbench/api/common/jsonValidationExtensionPoint',
  'workbench/contrib/codeEditor/common/languageConfigurationExtensionPoint',
  'workbench/contrib/customEditor/common/extensionPoint',
  'workbench/contrib/debug/common/debugSchemas',
  'workbench/contrib/debug/common/debugVisualizers',
  'workbench/contrib/localization/common/localization.contribution',
  'workbench/contrib/notebook/browser/notebookExtensionPoint',
  'workbench/contrib/snippets/browser/snippetsService',
  'workbench/contrib/speech/browser/speechService',
  'workbench/contrib/tasks/common/problemMatcher',
  'workbench/contrib/tasks/common/taskDefinitionRegistry',
  'workbench/contrib/terminal/common/terminalExtensionPoints',
  'workbench/contrib/terminalContrib/quickFix/browser/terminalQuickFixService',
  'workbench/contrib/welcomeGettingStarted/browser/gettingStartedExtensionPoint',
  'workbench/contrib/welcomeViews/common/viewsWelcome.contribution',
  'workbench/services/actions/common/menusExtensionPoint',
  'workbench/services/authentication/browser/authenticationService',
  'workbench/services/keybinding/browser/keybindingService',
  'workbench/services/label/common/labelService',
  'workbench/services/language/common/languageService',
  'workbench/services/remote/common/remoteExplorerService',
  'workbench/services/textMate/common/TMGrammars',
  'workbench/services/themes/browser/cssExtensionPoint',
  'workbench/services/themes/common/colorExtensionPoint',
  'workbench/services/themes/common/iconExtensionPoint',
  'workbench/services/themes/common/tokenClassificationExtensionPoint',
];
// The parts of the workbench that add settings, and keys for "when".
const parts = [
  'editor/common/config/editorConfigurationSchema',
  'platform/list/browser/listService',
  'platform/request/common/request',
  'platform/update/common/update.config.contribution',
  'workbench/browser/parts/editor/breadcrumbs',
  'workbench/browser/workbench.contribution',
  'workbench/browser/workbench.zenMode.contribution',
  'workbench/contrib/accessibilitySignals/browser/accessibilitySignal.contribution',
  'workbench/contrib/extensions/common/extensionsFileTemplate',
  'workbench/contrib/externalUriOpener/common/externalUriOpener.contribution',
  'workbench/contrib/mcp/browser/mcp.contribution',
  'workbench/contrib/tasks/browser/task.contribution',
  'workbench/services/themes/common/themeConfiguration',
  'editor/contrib/codeAction/browser/codeActionContributions',
  'platform/extensionManagement/common/extensionManagement',
  'platform/keyboardLayout/common/keyboardConfig',
  'platform/meteredConnection/common/meteredConnection.config.contribution',
  'workbench/browser/actions/developerActions',
  'workbench/browser/parts/editor/editorConfiguration',
  'workbench/common/configuration',
  'workbench/contrib/browserView/common/browserSearch',
  'workbench/contrib/browserView/common/browserZoomService',
  'workbench/contrib/browserView/electron-browser/browserView.contribution',
  'workbench/contrib/bulkEdit/browser/bulkEditService',
  'workbench/contrib/externalTerminal/electron-browser/externalTerminal.contribution',
  'workbench/contrib/imageCarousel/browser/imageCarousel.contribution',
  'workbench/contrib/interactive/browser/interactive.contribution',
  'workbench/contrib/issue/electron-browser/issue.contribution',
  'workbench/contrib/mediaPreview/browser/mediaPreview.contribution',
  'workbench/contrib/namedLayouts/browser/namedLayouts',
  'workbench/contrib/onboarding/browser/onboarding.contribution',
  'workbench/contrib/performance/electron-browser/performance.contribution',
  'workbench/contrib/remote/common/remote.contribution',
  'workbench/contrib/share/browser/share.contribution',
  'workbench/contrib/url/browser/url.contribution',
  'workbench/contrib/welcomeGettingStarted/browser/gettingStarted.contribution',
  'workbench/electron-browser/desktop.contribution',
  'workbench/services/configuration/browser/configurationService',
  'workbench/services/keybinding/browser/keyboardLayoutService',
  'workbench/services/themes/electron-browser/themes.contribution',
  ...['accessibility', 'codeActions', 'codeEditor', 'comments', 'customEditor', 'debug', 'dropOrPasteInto', 'emmet', 'extensions',
    'externalTerminal', 'files', 'folding', 'format', 'inlineCompletions', 'keybindings', 'languageDetection', 'localHistory', 'markers',
    'mergeEditor', 'multiDiffEditor', 'notebook', 'outline', 'output', 'preferences', 'remote', 'sash', 'scm', 'scrollLocking', 'search',
    'searchEditor', 'snippets', 'terminal', 'testing', 'themes', 'timeline', 'webview', 'workspace', 'workspaces',
  ].map(name => `workbench/contrib/${name}/browser/${name}.contribution`),
];
// These wait until the workbench asks for them.
const calls = {
  'workbench/contrib/tasks/common/jsonSchema_v2': ['updateProblemMatchers'],
  'workbench/services/themes/common/themeExtensionPoints': [
    'registerColorThemeExtensionPoint', 'registerFileIconThemeExtensionPoint', 'registerProductIconThemeExtensionPoint'],
  'workbench/services/themes/common/colorThemeSchema': ['registerColorThemeSchemas'],
  'workbench/services/themes/common/fileIconThemeSchema': ['registerFileIconThemeSchemas'],
  'workbench/services/themes/common/productIconThemeSchema': ['registerProductIconThemeSchemas'],
};
const names = ['vscode-extensions', 'language-configuration', 'color-theme', 'textmate-colors', 'workbench-colors', 'token-styling',
  'icon-theme', 'product-icon-theme', 'icons', 'extensions', 'global-snippets', 'launch', 'mcp', 'snippets', 'tasks'];
// This editor doesn't have what these settings are for.
const foreign = /^(agents?|agentsVoice|chat|github|inlineChat|telemetry)\./;

const scopes = [, 'application', 'machine', 'application-machine', 'window', 'resource', 'language-overridable', 'machine-overridable'];

// The window does the work of the Git extension, but its settings are the same.
function gitSettings() {
  const file = resolve(source, 'extensions/git/package.json');
  if (!existsSync(file)) unpack([root + '/extensions/git/package.json']);
  const { properties } = JSON.parse(readFileSync(file, 'utf8')).contributes.configuration;
  return Object.fromEntries(Object.entries(properties).map(([key, { scope = 'window', default: value }]) => [key, { scope, default: value }]));
}

// A page for modules that look at one while they load. Everything in it can be
// read and called, and nothing happens.
const page = `
const none = new Proxy(function () {}, {
  get(target, key) {
    if (key === Symbol.toPrimitive) return () => '';
    if (key === Symbol.iterator) return function* () {};
    if (key === 'then') return undefined;
    if (key === 'length') return 0;
    return none;
  },
  apply: () => none, construct: () => none, set: () => true, has: () => true,
});
for (const name of ['window', 'document', 'localStorage', 'matchMedia', 'MutationObserver', 'ResizeObserver', 'HTMLElement',
  'Element', 'Node', 'customElements', 'requestAnimationFrame', 'location', 'screen', 'UIEvent', 'MouseEvent', 'KeyboardEvent']) {
  if (!(name in globalThis)) globalThis[name] = none;
}
// The window of VS Code talks to Electron with this. The system is asked elsewhere.
globalThis.vscode ??= new Proxy({}, { get: (target, key) => key === 'process' ? undefined : none });
// On a Mac some modules look for pictures of the Touch Bar.
globalThis._VSCODE_FILE_ROOT = __dirname;
`;

export async function buildSchemas() {
  const schemas = resolve('dist/schemas');
  const script = resolve('dist/schemas.cjs');
  const state = resolve(schemas, 'state.txt');
  const wanted = sha256 + ['build-schemas.mjs', 'build-words.mjs', 'noted-words.mjs', 'src/schema-texts.mjs']
    .reduce((hash, file) => hash.update(readFileSync(resolve(import.meta.dirname, file))), createHash('sha256')).digest('hex');
  if (existsSync(state) && readFileSync(state, 'utf8') === wanted) return;
  rmSync(schemas, { recursive: true, force: true });
  mkdirSync(schemas, { recursive: true });
  const loaded = Object.entries(calls);
  await build({
    stdin: {
      resolveDir: import.meta.dirname, loader: 'js',
      contents: `
        ${[...modules, ...parts].map(name => `import 'vs/${name}.js';`).join('\n')}
        ${loaded.map(([name, list]) => `import { ${list.join(', ')} } from 'vs/${name}.js';`).join('\n')}
        import { Registry } from 'vs/platform/registry/common/platform.js';
        import { Extensions } from 'vs/platform/jsonschemas/common/jsonContributionRegistry.js';
        import { Extensions as Settings } from 'vs/platform/configuration/common/configurationRegistry.js';
        import { RawContextKey } from 'vs/platform/contextkey/common/contextkey.js';
        import { CommandsRegistry } from 'vs/platform/commands/common/commands.js';
        import { writeFileSync } from 'node:fs';
        import { noted } from './noted-words.mjs';
        import { changeTexts, lines } from './src/schema-texts.mjs';
        const save = (name, value) => writeFileSync(process.argv[2] + '/' + name + '.json', JSON.stringify(value));
        // Where each text comes from, for the translations of language packs.
        const modules = new Map(), texts = {};
        const note = text => {
          const [module, ...rest] = noted.get(text) ?? [];
          if (!module) return false;
          if (!modules.has(module)) modules.set(module, modules.size);
          return texts[text] = [modules.get(module), ...rest];
        };
        const write = (name, value) => {
          save(name, value);
          changeTexts(JSON.parse(JSON.stringify(value)), text => (note(text) || lines(text, text => noted.has(text)).forEach(note), text));
        };
        for (const add of [${loaded.flatMap(([, list]) => list).join(', ')}]) add();
        const all = Registry.as(Extensions.JSONContribution).getSchemaContributions().schemas;
        for (const name of ${JSON.stringify(names)}) {
          const schema = all['vscode://schemas/' + name];
          if (!schema) throw new Error('VS Code no longer declares the schema ' + name);
          write(name, schema);
        }
        const settings = Registry.as(Settings.Configuration).getConfigurationProperties();
        // What an administrator can fix. A test compares src/policies.json with it.
        const hidden = Registry.as(Settings.Configuration).getExcludedConfigurationProperties();
        write('policies', Object.entries({ ...hidden, ...settings }).flatMap(([setting, { policy, type, enum: choices, minimum }]) =>
          policy ? [{ name: policy.name, category: policy.category, setting, type, choices, minimum }] : [])
          .sort((a, b) => a.name < b.name ? -1 : 1));
        // Extensions get the usual values of settings that this editor doesn't have.
        write('core-settings', Object.fromEntries(Object.entries(settings).filter(([key]) => !key.startsWith('[')).map(([key, schema]) =>
          [key, { scope: ${JSON.stringify(scopes)}[schema.scope], ...!${foreign}.test(key) && { default: schema.default } }])));
        write('all-settings', Object.fromEntries(Object.entries(settings).filter(([key]) => !${foreign}.test(key)).map(([key, schema]) => {
          const { section, defaultDefaultValue, agentsWindow, restricted, policy, tags, experiment, source, ...rest } = schema;
          return [key, rest];
        })));
        write('context-keys', [...new Map([...RawContextKey.all()].map(({ key, type, description }) => [key, { key, type, description }])).values()]
          .sort((a, b) => a.key < b.key ? -1 : 1));
        // What a shortcut can pass to a command.
        write('arguments', Object.fromEntries([...CommandsRegistry.getCommands()].flatMap(([id, { metadata }]) => {
          const [first, ...others] = metadata?.args ?? [];
          return first?.schema && !others.length ? [[id, first.schema]] : [];
        })));
        save('texts', { modules: [...modules.keys()], texts });
        process.exit(0);`,
    },
    bundle: true, outfile: script, format: 'cjs', platform: 'node', target: 'node24', logLevel: 'error',
    alias: { vs: resolve(source, 'src/vs') }, banner: { js: page },
    loader: { '.css': 'empty', '.sh': 'text', '.zsh': 'text', '.fish': 'text', '.ps1': 'text', '.psm1': 'text', '.html': 'text',
      '.png': 'empty', '.svg': 'empty', '.mp3': 'empty' },
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } },
    plugins: [{
      name: 'packages', setup(build) {
        const { onResolve } = build;
        useWords(build, resolve(source, 'src'), './noted-words.mjs');
        // Loaded on demand by VS Code, and never needed to declare something.
        onResolve({ filter: /^[@a-z]/ }, ({ path }) => path.startsWith('vs/') ? undefined : { path, external: true });
      },
    }],
  });
  try { execFileSync(process.execPath, [script, schemas], { stdio: ['ignore', 'ignore', 'inherit'] }); }
  finally { rmSync(script, { force: true }); }
  writeFileSync(resolve(schemas, 'git-settings.json'), JSON.stringify(gitSettings()));
  writeFileSync(state, wanted);
}
