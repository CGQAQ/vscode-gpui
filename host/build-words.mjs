// Lets the bundled code of Code - OSS speak the language of a pack. Its own build
// counts all texts. Here each module looks for its texts by their names.
import { realpathSync } from 'node:fs';
import { relative, resolve, sep } from 'node:path';

/** `maker` is the module whose `speaks` gives the others their functions. */
export function useWords(build, folder, maker = './src/module-words.mjs') {
  const sources = realpathSync(folder);
  const nls = resolve(sources, 'vs/nls.ts');
  build.onResolve({ filter: /(?:^|\/)nls\.js$/ }, ({ importer }) => {
    const module = relative(sources, importer).replaceAll(sep, '/');
    if (/^vs\/.*\.ts$/.test(module)) return { path: module.slice(0, -3), namespace: 'words' };
  });
  build.onLoad({ filter: /.*/, namespace: 'words' }, ({ path }) => ({
    loader: 'js', resolveDir: import.meta.dirname,
    contents: `import { speaks } from ${JSON.stringify(maker)};
export * from ${JSON.stringify(nls)};
export const { localize, localize2 } = speaks(${JSON.stringify(path)});`,
  }));
}
