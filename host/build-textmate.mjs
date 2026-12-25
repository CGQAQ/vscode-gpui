// Only grammar data from the verified Code - OSS archive is bundled. No
// extension entry points, activation events or package assets are loaded.
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { root, sha256, source } from './code-oss.mjs';
import { unpack } from './unpack.mjs';

const packages = `
  bat clojure coffeescript cpp csharp css dart diff docker dotenv fsharp git-base go groovy
  handlebars hlsl html ini java javascript json julia latex less log lua make markdown-basics
  markdown-math objective-c perl php powershell pug python r razor restructuredtext ruby rust
  scss search-result shaderlab shellscript sql swift typescript-basics vb xml yaml
`.trim().split(/\s+/);

export function buildTextMate() {
  const marker = join(source, '.extracted-grammars-' + sha256);
  if (!existsSync(marker)) {
    const files = packages.flatMap(name => [
      `${root}/extensions/${name}/package.json`, `${root}/extensions/${name}/syntaxes`,
    ]);
    unpack([root + '/ThirdPartyNotices.txt', ...files]);
    writeFileSync(marker, '');
  }
  const entries = new Map(), languages = new Map();
  for (const name of packages) {
    const dir = join(source, 'extensions', name);
    const manifest = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
    for (const { scopeName, language, path, injectTo = [], tokenTypes, balancedBracketScopes, unbalancedBracketScopes } of
      manifest.contributes.grammars) {
      if (!/^(?:\.\/)?syntaxes\/[^/\\]+$/.test(path) || !scopeName) {
        throw new Error(`Review the bundled grammar in ${name}: ${path}`);
      }
      const raw = readFileSync(join(dir, path));
      if (raw.length > 8 * 1024 * 1024) throw new Error('Unexpected grammar size for ' + scopeName);
      // Keep the original JSON or plist, including upstream attribution.
      const gzip = gzipSync(raw, { level: 9 }).toString('base64');
      entries.set(scopeName, { scopeName, injectTo, gzip, tokenTypes, balancedBracketScopes, unbalancedBracketScopes });
      if (language) languages.set(language, scopeName);
    }
  }
  mkdirSync('dist', { recursive: true });
  copyFileSync(join(source, 'ThirdPartyNotices.txt'), 'dist/Code-OSS-ThirdPartyNotices.txt');
  return { languages: [...languages], entries: [...entries.values()] };
}
