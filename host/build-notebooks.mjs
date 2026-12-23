// Bundle the format of Jupyter notebooks and the renderer of standard outputs
// from the same verified archive as the extension host.
import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { archive, root, sha256, source } from './code-oss.mjs';

const output = 'dist/notebooks';

function extract(utf8) {
  const marker = join(source, '.extracted-notebooks-' + sha256);
  if (existsSync(marker)) return;
  const names = ['ipynb', 'notebook-renderers'].map(name => `${root}/extensions/${name}`);
  execFileSync('tar', ['xzf', archive, ...utf8, '-C', '.cache', ...names], { stdio: 'inherit' });
  writeFileSync(marker, '');
}

function describe(name, change) {
  const dir = join(source, 'extensions', name), target = join(output, name);
  const { scripts, dependencies, devDependencies, browser, repository, icon, ...manifest } =
    JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
  change(manifest);
  mkdirSync(target, { recursive: true });
  writeFileSync(join(target, 'package.json'), JSON.stringify(manifest));
  copyFileSync(join(dir, 'package.nls.json'), join(target, 'package.nls.json'));
  return { dir, target };
}

export async function buildNotebooks(utf8, license) {
  extract(utf8);
  const banner = { js: '/* Code - OSS notebooks\n' + license + '\n*/' };
  const ipynb = describe('ipynb', manifest => {
    const { contributes } = manifest;
    // The serializer looks for its worker beside a main file in `dist`.
    manifest.main = './dist/ipynbMain.node.js';
    // The workbench has the commands for outputs itself, and it draws the
    // pictures attached to Markdown cells.
    const own = ({ command }) => !command.startsWith('notebook.cellOutput.');
    contributes.commands = contributes.commands.filter(own);
    contributes.menus.commandPalette = contributes.menus.commandPalette.filter(own);
    delete contributes.menus['webview/context'];
    delete contributes.notebookRenderer;
  });
  const renderers = describe('notebook-renderers', () => {});
  await Promise.all([
    build({
      entryPoints: ['ipynbMain.node', 'notebookSerializerWorker'].map(name => join(ipynb.dir, 'src', name + '.ts')),
      outdir: join(ipynb.target, 'dist'),
      platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], tsconfigRaw: {}, bundle: true, banner,
      alias: {
        'detect-indent': resolve('stand-ins/detect-indent.mjs'),
        '@enonic/fnv-plus': resolve('stand-ins/fnv-plus.mjs'),
      },
    }),
    build({
      entryPoints: [join(renderers.dir, 'src/index.ts')], outdir: join(renderers.target, 'renderer-out'),
      platform: 'browser', format: 'esm', target: 'es2024', tsconfigRaw: {}, bundle: true, banner,
    }),
  ]);
}
