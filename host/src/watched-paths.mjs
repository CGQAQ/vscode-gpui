// What files.watcherExclude and files.watcherInclude mean for a folder.
import { realpathSync } from 'node:fs';
import { isAbsolute, join, relative, resolve } from 'node:path';
import { parseWatcherPatterns } from 'vs/platform/files/common/watcher.js';
import { documentSettings } from './settings.mjs';
import { isWithin } from './workspace.mjs';

const ignoreCase = process.platform !== 'linux';
const glob = /[*?{[]/;

/** Tests whether a path matches. A pattern that is a path covers everything inside of it. */
export function matcher(folder, patterns) {
  const plain = pattern => typeof pattern === 'string' && !glob.test(pattern);
  const paths = patterns.filter(plain).map(path => resolve(folder, path));
  const globs = parseWatcherPatterns(folder, patterns.filter(pattern => !plain(pattern)), ignoreCase);
  return path => globs.some(match => match(path)) || paths.some(base => isWithin(base, path));
}

/** Changes inside of a linked folder are not reported to the one that has the link. */
function linked(folder, path) {
  try {
    return realpathSync(path) !== join(realpathSync(folder), relative(folder, path));
  } catch {
    return false;
  }
}

/** The patterns to leave out, and the paths that need a watcher of their own. */
export function watchedPaths(configuration, folder) {
  const settings = documentSettings(configuration, { path: folder });
  const rules = settings.getValue('files.watcherExclude') ?? {};
  const listed = settings.getValue('files.watcherInclude');
  const paths = (Array.isArray(listed) ? listed : [])
    .filter(path => typeof path === 'string' && path)
    // An absolute path counts only below the folder.
    .filter(path => !isAbsolute(path) || isWithin(folder, path))
    .map(path => resolve(folder, path));
  return {
    excludes: Object.keys(rules).filter(key => key && rules[key] === true),
    includes: [...new Set(paths)].filter(path => !isWithin(folder, path) || linked(folder, path)),
  };
}
