// Bundles tests of VS Code for one run in the app.
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';

const host = resolve(import.meta.dirname, '../../host');
const need = createRequire(join(host, 'package.json'));

/** What tests take from Mocha and from the test runner of Node.js. */
const runners = {
  mocha: '',
  'node:test': ['suite', 'describe', 'test', 'it', 'before', 'after', 'beforeEach', 'afterEach']
    .map(name => `exports.${name} = (...args) => globalThis.${name}(...args);`).join('\n'),
};

const withRunners = {
  name: 'runners', setup(build) {
    build.onResolve({ filter: /^(?:mocha|node:test)$/ }, ({ path }) => ({ path, namespace: 'runner' }));
    build.onLoad({ filter: /.*/, namespace: 'runner' }, ({ path }) => ({ contents: runners[path], loader: 'js' }));
  },
};

/**
 * Compiles each file as VS Code does it for its tests. In such modules a test
 * can replace what another file exports.
 */
function modules(folder, read, packages) {
  const ts = need('typescript');
  const compilerOptions = {
    module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React,
    esModuleInterop: true, experimentalDecorators: true, useDefineForClassFields: false,
  };
  return {
    name: 'modules', setup(build) {
      build.onResolve({ filter: /.*/ }, ({ path }) => {
        const name = Object.keys(packages).find(name => path === name || path.endsWith('/' + name));
        if (name) return { path: name, namespace: 'package' };
      });
      build.onLoad({ filter: /.*/, namespace: 'package' }, ({ path }) => ({ contents: packages[path], loader: 'js', resolveDir: host }));
      build.onLoad({ filter: /\.tsx?$/ }, ({ path }) => {
        if (!resolve(path).startsWith(folder)) return;
        const { outputText } = ts.transpileModule(read(path), { fileName: path, compilerOptions });
        // The results of VS Code's compiler are as deep below the folder.
        const here = JSON.stringify(dirname(path));
        return { contents: outputText.replace(/\bimport\.meta\.dirname\b|\b__dirname\b/g, here), loader: 'js', resolveDir: dirname(path) };
      });
    },
  };
}

/**
 * `load` has an entry for each file: its name and the path below `folder`.
 * With `page` they run in a page and not in the extension host.
 */
export async function bundle({ folder, load, outfile, read = path => readFileSync(path, 'utf8'), alias = {}, packages = {}, plugins = [], plain, page }) {
  const own = name => join(import.meta.dirname, name);
  const files = load.map(([name, path]) => `[${JSON.stringify(name)}, () => require(${JSON.stringify('./' + path)})],`);
  const contents = [
    `const { start } = require(${JSON.stringify(own('runner.js'))});`,
    page ? `start(undefined, [` : `exports.activate = context => { start(context, [`, ...files,
    page ? `], options);` : `], require('../options.json')); };`,
  ].join('\n');
  const { build } = need('esbuild');
  const common = { bundle: true, sourcemap: 'inline', logLevel: 'error', banner: { js: '"use strict";' } };
  const extension = { ...common, platform: 'node', format: 'cjs', outfile, external: ['vscode', '../options.json'] };
  if (page) {
    const contents = `exports.activate = () => require(${JSON.stringify(own('page.js'))}).start(require('../options.json'));`;
    await build({ ...extension, stdin: { contents, resolveDir: folder, loader: 'js' } });
    alias = { ...alias, assert: own('assert.js'), 'node:assert': own('assert.js') };
    packages = { ...packages, 'tell.js': `module.exports = require(${JSON.stringify(own('page-tell.js'))});`, vscode: '' };
  }
  await build({
    ...page ? { ...common, platform: 'browser', format: 'iife', outfile: join(dirname(outfile), 'page.js') } : extension,
    stdin: { contents, resolveDir: folder, loader: 'js' },
    ...plain ? { plugins: [withRunners] } : {
      nodePaths: [join(host, 'node_modules')], absWorkingDir: host,
      alias: {
        ...alias, sinon: own('sinon.js'),
        // These only have an entry for modules.
        'jsonc-parser': join(host, 'node_modules/jsonc-parser/lib/esm/main.js'),
        'vscode-css-languageservice': join(host, 'node_modules/vscode-css-languageservice/lib/esm/cssLanguageService.js'),
        'vscode-html-languageservice': join(host, 'node_modules/vscode-html-languageservice/lib/esm/htmlLanguageService.js'),
      },
      plugins: [withRunners, ...plugins, modules(resolve(folder), read, packages)],
    },
  });
}
