// Bundle VS Code's own unit tests with its real editor, to run them in Node.
// bundle.mjs OUT TEST...   The tests are named from src/vs.
import { existsSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
const [out, ...tests] = process.argv.slice(2);
const here = import.meta.dirname, host = resolve(here, '../../host');
const { build } = createRequire(resolve(host, 'package.json'))('esbuild');
// host/build.mjs has put the sources there.
const name = existsSync(resolve(host, '.cache')) && readdirSync(resolve(host, '.cache')).find(name => /^microsoft-vscode-\w+$/.test(name));
if (!name) throw Error('Run "npm run build" in host first.');
const source = resolve(host, '.cache', name, 'src/vs');
const load = path => `require(${JSON.stringify(resolve(source, path))})`;
await build({
  stdin: { contents: `module.exports = { ...${load('editor/test/browser/testCodeEditor.ts')}, ...${load('editor/browser/editorExtensions.ts')},
    ...${load('editor/browser/coreCommands.ts')}, ...${load('editor/common/viewModel/viewModelImpl.ts')}, ...${load('editor/common/model/textModel.ts')},
    ...${load('editor/common/languages/languageConfigurationRegistry.ts')}, ...${load('editor/common/core/selection.ts')}, ...${load('editor/common/languages/language.ts')}, ...${load('platform/commands/common/commands.ts')},
    ...${load('platform/storage/common/storage.ts')}, ...${load('platform/instantiation/common/serviceCollection.ts')}, ...${load('editor/contrib/find/browser/findController.ts')},
    ...${load('editor/common/languages.ts')}, ...${load('platform/contextkey/common/contextkey.ts')},
    ...${load('workbench/contrib/snippets/browser/snippetsFile.ts')} };\n`
    + `globalThis.recorder?.(module.exports);\n`
    + tests.map(t => `globalThis.testFile = ${JSON.stringify(t)}; ${load(t)}; globalThis.loaded?.();`).join('\n'), resolveDir: here, loader: 'js' },
  outfile: resolve(out), bundle: true, format: 'cjs', platform: 'node', target: 'node24',
  tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false } },
  loader: { '.css': 'empty', '.svg': 'empty', '.ttf': 'empty' },
  packages: 'external', alias: { sinon: resolve(here, 'sinon.cjs') }, logLevel: 'error', define: { 'import.meta.url': '""' }, sourcemap: 'inline',
});
