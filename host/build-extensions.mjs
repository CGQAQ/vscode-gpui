// Bundle the small extensions that come with VS Code from the same verified
// archive as the extension host. Their code stays as it is, and the ordinary
// loader runs them. A new one needs a line here.
import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { archive, root, sha256, source } from './code-oss.mjs';

const output = 'dist/extensions';

/** The entry point of each extension, and the files that its manifest names. */
const extensions = {
  'extension-editing': { main: 'src/extensionEditingMain.ts', files: ['images/icon.png'] },
  'git-base': { main: 'src/extension.ts', files: ['languages', 'syntaxes', 'resources/icons/git.png'] },
  'merge-conflict': { main: 'src/mergeConflictMain.ts', files: ['media/icon.png'] },
  'references-view': { main: 'src/extension.ts', files: ['media/icon.png'] },
  'search-result': { main: 'src/extension.ts', files: ['images/icon.png', 'syntaxes/searchResult.tmLanguage.json'] },
};

// Packages that are not in node_modules. Each file has what the extensions use.
const standIns = {
  '@vscode/extension-telemetry': 'telemetry.mjs',
  parse5: 'parse5.mjs',
};

function manifest(dir) {
  const { scripts, dependencies, devDependencies, browser, repository, bugs, aiKey, ...rest } =
    JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
  return { ...rest, main: './extension.cjs' };
}

function extract(utf8) {
  const names = Object.keys(extensions).filter(name => !existsSync(join(source, `.extracted-${name}-${sha256}`)));
  if (!names.length) return;
  execFileSync('tar', ['xzf', archive, ...utf8, '-C', '.cache', ...names.map(name => `${root}/extensions/${name}`)],
    { stdio: 'inherit' });
  for (const name of names) writeFileSync(join(source, `.extracted-${name}-${sha256}`), '');
}

export async function buildExtensions(utf8, license) {
  extract(utf8);
  mkdirSync(output, { recursive: true });
  for (const name of readdirSync(output)) {
    if (!Object.hasOwn(extensions, name)) rmSync(join(output, name), { recursive: true });
  }
  await Promise.all(Object.entries(extensions).map(async ([name, { main, files }]) => {
    const dir = join(source, 'extensions', name), target = join(output, name);
    const description = manifest(dir);
    if (description.publisher !== 'vscode' || description.name !== name) throw new Error('Review the manifest of ' + name);
    mkdirSync(target, { recursive: true });
    writeFileSync(join(target, 'package.json'), JSON.stringify(description));
    for (const file of ['package.nls.json', ...files]) cpSync(join(dir, file), join(target, file), { recursive: true });
    await build({
      entryPoints: [join(dir, main)], outfile: join(target, 'extension.cjs'),
      platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], bundle: true,
      tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
      // jsonc-parser's UMD entry resolves AMD modules dynamically.
      mainFields: ['module', 'main'], logLevel: 'warning',
      banner: { js: `/* Code - OSS ${name}\n${license}\n*/` },
      alias: Object.fromEntries(Object.entries(standIns).map(([id, file]) => [id, resolve('stand-ins', file)])),
    });
  }));
}
