const { isAbsolute, join, relative } = require('node:path');
const { pathToFileURL } = require('node:url');

/**
 * Schemas that extensions bring for the files they know. VS Code would load
 * those from the web. Nothing is loaded from there here.
 */
module.exports = extensions => {
  const schemas = [], roots = new Set();
  for (const { extensionPath, packageJSON } of extensions) {
    const list = packageJSON?.contributes?.jsonValidation;
    if (!Array.isArray(list)) continue;
    for (const { fileMatch, url } of list) {
      const patterns = typeof fileMatch === 'string' ? [fileMatch] : fileMatch;
      if (typeof url !== 'string' || !Array.isArray(patterns) || !patterns.every(s => typeof s === 'string')) continue;
      let uri = url;
      if (url.startsWith('./')) {
        const file = join(extensionPath, url), inside = relative(extensionPath, file);
        if (inside.startsWith('..') || isAbsolute(inside)) continue;
        roots.add(extensionPath);
        uri = pathToFileURL(file).href;
      } else if (!url.startsWith('vscode://schemas/')) continue;
      schemas.push({ uri, fileMatch: patterns.map(name => /^(\w+:\/\/|\/|!)/.test(name) ? name : '/' + name) });
    }
  }
  return { schemas, roots: [...roots] };
};
