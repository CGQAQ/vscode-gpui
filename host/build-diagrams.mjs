// The pages of the extension for diagrams: its scripts for the preview of
// Markdown, its editor, and the tab of one diagram, with the drawings of this
// project.
import { build } from 'esbuild';
import { readFileSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { source } from './code-oss.mjs';

const ICONS = ['move', 'zoom-in', 'zoom-out', 'screen-normal'];

/** The style of the icons in these pages. */
function icons() {
  const library = readFileSync(join(source, 'src/vs/base/common/codiconsLibrary.ts'), 'utf8');
  const common = readFileSync(join(source, 'src/vs/base/browser/ui/codicons/codicon/codicon.css'), 'utf8');
  return common + ICONS.map(name => {
    const [, code] = library.match(new RegExp(`register\\('${name}', 0x([\\da-f]+)\\)`)) ?? [];
    if (!code) throw new Error('Review the icon ' + name);
    return `.codicon-${name}::before { content: "\\${code}"; }\n`;
  }).join('');
}

const loader = { '.ttf': 'dataurl' }, tsconfigRaw = { compilerOptions: { target: 'es2024' } };
const styles = { name: 'icons', setup(context) {
  context.onResolve({ filter: /^@vscode\/codicons\/dist\/codicon\.css$/ }, () => ({ path: 'codicon.css', namespace: 'icons' }));
  context.onLoad({ filter: /./, namespace: 'icons' }, () => ({ contents: icons(), loader: 'css', resolveDir: resolve('../assets/codicons') }));
} };
// The controls bring their style along as text.
const text = { name: 'style-text', setup(context) {
  context.onLoad({ filter: /diagramStyles\.css$/ }, async ({ path }) => {
    const { outputFiles: [css] } = await build({ entryPoints: [path], bundle: true, minify: true, write: false, loader, tsconfigRaw, plugins: [styles] });
    return { contents: `export default ${JSON.stringify(css.text)};`, loader: 'js' };
  });
} };

export async function buildPages(dir, target, { alias, license }) {
  const scripts = join(resolve(dir), 'preview-src'), outdir = join(target, 'webview-out');
  rmSync(outdir, { recursive: true, force: true });
  await build({
    entryPoints: {
      'markdown-preview': join(scripts, 'markdown/index.ts'),
      'diagram-editor': join(scripts, 'chat/index-editor.ts'),
      'markdown-editor': join(scripts, 'markdownEditor/index.ts'),
      codicon: '@vscode/codicons/dist/codicon.css',
    },
    outdir, platform: 'browser', format: 'esm', target: 'es2024', bundle: true, minify: true, splitting: true,
    logLevel: 'warning', legalComments: 'none', banner: { js: `/* Code - OSS\n${license}\n*/`, css: `/* Code - OSS\n${license}\n*/` }, loader, plugins: [styles, text], alias,
    chunkNames: 'chunk-[hash]', tsconfigRaw,
  });
}
