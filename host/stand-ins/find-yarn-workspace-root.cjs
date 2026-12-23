// The folder of the workspace that a package belongs to, like the package
// "find-yarn-workspace-root". The first manifest with workspaces decides.
const { readFileSync } = require('node:fs');
const { dirname, join, relative, resolve } = require('node:path');
const picomatch = require('picomatch');

function workspaces(folder) {
  let text;
  try { text = readFileSync(join(folder, 'package.json'), 'utf8'); }
  catch { return; }
  const list = JSON.parse(text).workspaces;
  return Array.isArray(list) ? list : Array.isArray(list?.packages) ? list.packages : undefined;
}

module.exports = initial => {
  const from = resolve(initial);
  for (let folder = from; ; folder = dirname(folder)) {
    const patterns = workspaces(folder);
    if (patterns) {
      const inside = relative(folder, from).replaceAll('\\', '/');
      return !inside || picomatch(patterns)(inside) ? folder : null;
    }
    if (dirname(folder) === folder) return null;
  }
};
