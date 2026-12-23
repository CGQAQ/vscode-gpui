// The schemas of VS Code's own files: manifests, themes and languages of
// extensions. They are made where VS Code makes them, by loading the modules
// that declare them, and are written once per build.
import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { source } from './code-oss.mjs';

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
// These wait until the workbench asks for them.
const calls = {
  'workbench/services/themes/common/themeExtensionPoints': [
    'registerColorThemeExtensionPoint', 'registerFileIconThemeExtensionPoint', 'registerProductIconThemeExtensionPoint'],
  'workbench/services/themes/common/colorThemeSchema': ['registerColorThemeSchemas'],
  'workbench/services/themes/common/fileIconThemeSchema': ['registerFileIconThemeSchemas'],
  'workbench/services/themes/common/productIconThemeSchema': ['registerProductIconThemeSchemas'],
};
const names = ['vscode-extensions', 'language-configuration', 'color-theme', 'textmate-colors', 'workbench-colors', 'token-styling',
  'icon-theme', 'product-icon-theme', 'icons'];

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
`;

export async function buildSchemas() {
  const schemas = resolve('dist/schemas');
  const script = resolve('dist/schemas.cjs');
  rmSync(schemas, { recursive: true, force: true });
  mkdirSync(schemas, { recursive: true });
  const loaded = Object.entries(calls);
  await build({
    stdin: {
      resolveDir: import.meta.dirname, loader: 'js',
      contents: `
        ${modules.map(name => `import 'vs/${name}.js';`).join('\n')}
        ${loaded.map(([name, list]) => `import { ${list.join(', ')} } from 'vs/${name}.js';`).join('\n')}
        import { Registry } from 'vs/platform/registry/common/platform.js';
        import { Extensions } from 'vs/platform/jsonschemas/common/jsonContributionRegistry.js';
        import { writeFileSync } from 'node:fs';
        for (const add of [${loaded.flatMap(([, list]) => list).join(', ')}]) add();
        const all = Registry.as(Extensions.JSONContribution).getSchemaContributions().schemas;
        for (const name of ${JSON.stringify(names)}) {
          const schema = all['vscode://schemas/' + name];
          if (!schema) throw new Error('VS Code no longer declares the schema ' + name);
          writeFileSync(process.argv[2] + '/' + name + '.json', JSON.stringify(schema));
        }
        process.exit(0);`,
    },
    bundle: true, outfile: script, format: 'cjs', platform: 'node', target: 'node24', logLevel: 'error',
    alias: { vs: resolve(source, 'src/vs') }, banner: { js: page },
    loader: { '.css': 'empty', '.sh': 'text', '.zsh': 'text' },
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } },
    plugins: [{
      name: 'packages', setup({ onResolve }) {
        // Loaded on demand by VS Code, and never needed to declare something.
        onResolve({ filter: /^[@a-z]/ }, ({ path }) => path.startsWith('vs/') ? undefined : { path, external: true });
      },
    }],
  });
  try { execFileSync(process.execPath, [script, schemas], { stdio: ['ignore', 'ignore', 'inherit'] }); }
  finally { rmSync(script, { force: true }); }
}
