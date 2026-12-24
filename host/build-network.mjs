// The proxy library of VS Code loads a large network client at once. That is
// needed only when an extension sends something, and extensions start sooner
// without it. The rest of the library is unchanged.
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const LIBRARY = '@vscode/proxy-agent', FILE = 'proxy-agent.cjs';
const changes = [
  ['const undici = __importStar(require("undici"));',
    'const undici = new Proxy({}, { get: (_, name) => require("undici")[name] });'],
  ['class ProxyDispatcher extends undici.Dispatcher {',
    `let Dispatcher;
function ProxyDispatcher(...values) { return new (Dispatcher ??= makeDispatcher())(...values); }
const makeDispatcher = () => class ProxyDispatcher extends undici.Dispatcher {`],
  ['//# sourceMappingURL=index.js.map', ''],
];

export function buildNetwork() {
  const require = createRequire(import.meta.url), path = require.resolve(LIBRARY);
  let source = readFileSync(path, 'utf8');
  for (const [old, text] of changes) {
    if (source.split(old).length !== 2) throw new Error(`Review ${LIBRARY}: ${old}`);
    source = source.replace(old, () => text);
  }
  const names = Object.keys(require(LIBRARY)).filter(name => name !== '__esModule');
  // Whoever asks for the library later gets this one, as VS Code adds to it.
  writeFileSync('dist/' + FILE, `const Module = require('node:module');
const path = require.resolve('${LIBRARY}');
const library = new Module(path, module);
library.filename = path;
require.cache[path] = library;
(function (exports, require, module, __filename, __dirname) {
${source}
})(library.exports, Module.createRequire(path), library, path, require('node:path').dirname(path));
library.loaded = true;
module.exports = library.exports;
// These names are for \`import\`.
0 && (module.exports = { ${names.join(', ')} });
`);
}

/** The host uses that file. */
export function useNetwork(build) {
  build.onResolve({ filter: /^@vscode\/proxy-agent$/ }, () => ({ path: './' + FILE, external: true }));
}
