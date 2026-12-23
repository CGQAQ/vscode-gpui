import path from 'node:path';

// path.win32.isAbsolute also accepts UNC, device namespaces and paths rooted
// on an implicit drive. Even probing those paths can initiate network I/O.
export function localPath(file, paths = path) {
  if (typeof file !== 'string' || !paths.isAbsolute(file)) return false;
  if (paths.sep !== '\\') return true;
  return /^[A-Za-z]:[\\/]/.test(file) && file.slice(3).split(/[\\/]/).every(part =>
    !/[:<>"|?*]/.test(part) && !/^(?:con|prn|aux|nul|conin\$|conout\$|com[1-9¹²³]|lpt[1-9¹²³]) *(?:\.|$)/i.test(part));
}

export function resolveLocal(base, value, paths = path) {
  if ((paths.isAbsolute(value) || (paths.sep === '\\' && /^[a-z]:/i.test(value))) && !localPath(value, paths)) {
    throw new Error('Invalid MCP path.');
  }
  const candidate = paths.resolve(base, value);
  if (!localPath(candidate, paths)) throw new Error('Invalid MCP path.');
  return candidate;
}

// Windows paths ignore case, and URI.fsPath lowercases a drive that a policy
// probably spells in upper case. A denial has to match every spelling.
export function sameCommand(a, b, paths = path) {
  const fold = value => paths.sep === '\\' ? value.toLowerCase().replaceAll('/', '\\') : value;
  return a.length === b.length && a.every((value, i) => fold(value) === fold(b[i]));
}

export function executables(command, search, paths = path) {
  const file = paths.sep === '\\' && !command.toLowerCase().endsWith('.exe') ? command + '.exe' : command;
  if (paths.isAbsolute(file)) return localPath(file, paths) ? [file] : [];
  if (/[\\/:]/.test(file)) return [];
  return search.split(paths.delimiter).filter(dir => localPath(dir, paths))
    .map(dir => paths.join(dir, file)).filter(item => localPath(item, paths));
}
