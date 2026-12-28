import { constants } from 'node:fs';
import { open, readdir, realpath, stat } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { setImmediate as yieldTurn } from 'node:timers/promises';
import { parse, parseExcludeExpression, evaluateExcludeTreeEntry } from 'vs/base/common/glob.js';
import { URI } from 'vs/base/common/uri.js';
import { IgnoreFile } from 'vs/workbench/services/search/common/ignoreFile.js';
import { containingFolder, isWithin } from '../workspace.mjs';
import { fileEncodings } from '../file-encodings.mjs';
import { decodeForSearch, openEncoding, signature } from '../text-encoding.mjs';

export const filesExclude = { '**/.git': true, '**/.svn': true, '**/.hg': true, '**/.jj': true,
  '**/.DS_Store': true, '**/Thumbs.db': true };
export const searchExclude = { '**/node_modules': true, '**/bower_components': true, '**/*.code-search': true };
const slash = path => path.split(sep).join('/');
const array = value => Array.isArray(value) ? value : [value];
// So many folders are read at the same time, before their turn comes.
const ahead = 24;
const list = path => readdir(path, { withFileTypes: true }).catch(() => []);

// Snapshot settings for this query, including resource-specific folder layers.
export function settings(configuration, folder, options) {
  const layers = [configuration.defaults, configuration.userLocal, configuration.workspace,
    configuration.folders[folder.index]?.[1]].filter(Boolean);
  const read = key => layers.map(layer => layer.getValue(key)).filter(value => value !== undefined);
  const excludes = Object.create(null);
  if (!options.disregardExcludeSettings) {
    Object.assign(excludes, filesExclude, ...read('files.exclude'));
    if (!options.disregardSearchExcludeSettings) {
      Object.assign(excludes, searchExclude, ...read('search.exclude'));
    }
  }
  return {
    excludes,
    ignore: !(options.disregardIgnoreFiles ?? (read('search.useIgnoreFiles').at(-1) === false)),
    follow: !(options.ignoreSymlinks ?? (read('search.followSymlinks').at(-1) === false)),
    encodingAt: fileEncodings(configuration, folder),
  };
}

// Extensions may pass either a VS Code ID or an existing TextDecoder
// spelling, such as 'windows-1252' or 'shift_jis'.
function searchEncoding(id) {
  if (typeof id !== 'string') return;
  const key = id.toLowerCase().replace(/[-_]/g, '');
  if (key === 'big5') return 'big5hkscs';
  if (key === 'macintosh') return 'macroman';
  if (key === 'ibm866') return 'cp866';
  return openEncoding(key);
}

// Never derive a path to open from a glob. Match only names discovered under
// the requested base. A symlink can point inside that base but never leave it.
export async function readText(path, encoding, size, forced, tooLarge = () => {}) {
  let file;
  try {
    file = await open(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    const metadata = await file.stat();
    if (!metadata.isFile()) return;
    if (metadata.size > size) {
      const { buffer } = await file.read(Buffer.alloc(8192), 0, 8192);
      if (signature(buffer) || !buffer.includes(0)) tooLarge();
      return;
    }
    const bytes = Buffer.alloc(metadata.size);
    let offset = 0;
    while (offset < bytes.length) {
      const { bytesRead } = await file.read(bytes, offset, bytes.length - offset);
      if (!bytesRead) break;
      offset += bytesRead;
    }
    return decodeForSearch(bytes.subarray(0, offset), encoding, searchEncoding(forced));
  } catch {
    // Files can disappear during traversal. Skip unreadable and binary files.
  } finally {
    await file?.close();
  }
}

function explicitExcludes(options, ignoreCase) {
  return (options.excludePattern ?? []).map(({ pattern, uri }) => {
    const match = parse(pattern, { ignoreCase, trimForExclusions: true });
    if (uri && uri.scheme !== 'file') return () => false;
    const base = uri && URI.revive(uri).fsPath;
    return (path, rel, name) => base
      ? isWithin(base, path) && match(slash(relative(base, path)), name) : match(rel, name);
  });
}

export async function* localFiles(workspace, configuration, folder, options, token, buffers) {
  const pattern = options.includePattern ?? options.filePattern ?? '**/*';
  // API globs default to case-sensitive matching on every platform.
  const ignoreCase = options.ignoreGlobCase ?? false;
  const patterns = array(pattern).filter(p => typeof p === 'string' && p.length <= 4096 && !isAbsolute(p))
    .map(p => p.replace(/^\.\//, ''));
  const includes = patterns.map(p => parse(p, { ignoreCase }));
  const recursive = patterns.some(p => p.includes('/') || p.includes('**'));
  if (!includes.length) return;
  const excludes = explicitExcludes(options, ignoreCase);
  const seen = new Set();
  const extra = new Map();
  for (const path of buffers?.keys() ?? []) {
    const dir = dirname(path);
    if (!extra.has(dir)) extra.set(dir, []);
    extra.get(dir).push(basename(path));
  }
  let visits = 0;
  const nested = new Set(workspace.folders.map(f => resolve(f.uri.fsPath)));
  const roots = folder ? [URI.revive(folder)] : workspace.folders.map(f => f.uri);
  for (const root of roots) {
    if (token.isCancellationRequested) return;
    if (root.scheme !== 'file') continue;
    const base = resolve(root.fsPath);
    // A pattern can name a folder anywhere.
    const owner = containingFolder(workspace.folders, base) ?? { uri: root };
    const canonical = await realpath(base).catch(() => undefined);
    if (!canonical || !isWithin(owner.uri.fsPath, canonical)) continue;
    const config = settings(configuration, owner, options);
    const rules = parseExcludeExpression(config.excludes, { ignoreCase, trimForExclusions: true });
    const aliases = new Set();
    const stack = [{ dir: base, prefix: '', actual: canonical, ancestors: new Set() }];
    while (stack.length) {
      if (token.isCancellationRequested) return;
      for (const next of stack.slice(-ahead)) next.entries ??= list(next.actual);
      const { dir, prefix, actual, ancestors, parent, hidden, entries: found } = stack.pop();
      if (ancestors.has(actual) || ancestors.size >= 128) continue;
      // A symlink DAG can otherwise lead to exponentially many traversals.
      if (actual !== dir) {
        if (aliases.has(actual)) continue;
        aliases.add(actual);
      }
      const entries = await found;
      const names = new Set(entries.map(entry => entry.name));
      for (const name of extra.get(dir) ?? []) {
        if (!names.has(name)) {
          names.add(name);
          entries.push({ name, isFile: () => true, isDirectory: () => false, isSymbolicLink: () => false });
        }
      }
      let ignore = parent;
      if (config.ignore) {
        for (const name of ['.gitignore', '.ignore', '.rgignore']) {
          if (!names.has(name)) continue;
          const content = await readText(join(actual, name), 'utf8', 128 * 1024);
          if (content) ignore = new IgnoreFile(content, '/' + prefix, ignore, ignoreCase);
        }
      }
      const parents = new Set(ancestors).add(actual);
      const inside = folder => folder.endsWith(sep) ? folder : folder + sep;
      const [within, really] = [inside(dir), inside(actual)];
      for (let entry of entries) {
        if (++visits % 256 === 0) await yieldTurn();
        if (token.isCancellationRequested) return;
        const { name } = entry;
        const path = within + name;
        const rel = prefix + name;
        if (excludes.some(test => test(path, rel, name))) continue;
        let target = really + name;
        if (entry.isSymbolicLink()) {
          if (!config.follow) continue;
          target = await realpath(target).catch(() => undefined);
          if (!target || !isWithin(canonical, target)) continue;
          entry = await stat(target).catch(() => undefined);
          if (!entry) continue;
        }
        const isDirectory = entry.isDirectory();
        const decision = evaluateExcludeTreeEntry(rules, {
          path: rel, basename: name, isDirectory, isParentExcluded: !!hidden, hasSibling: sibling => names.has(sibling),
          isHidden: () => ignore && !ignore.isPathIncludedInTraversal('/' + rel, isDirectory),
        });
        if (!decision.isVisited) continue;
        if (isDirectory) {
          if (!recursive || (!folder && nested.has(path))) continue;
          stack.push({ dir: path, prefix: rel + '/', actual: target, parent: ignore, hidden: decision.isExcluded, ancestors: parents });
        } else if (entry.isFile() && !seen.has(path) && includes.some(match => match(rel, name))) {
          seen.add(path);
          yield { path, target, encoding: buffers && config.encodingAt(target) };
        }
      }
    }
  }
}
