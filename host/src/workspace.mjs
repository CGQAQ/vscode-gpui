import { basename, isAbsolute, relative, resolve, sep } from 'node:path';
import { URI } from 'vs/base/common/uri.js';

// Rust resolves workspace-file entries before launching the host. Treat the
// launch snapshot as authoritative, including the order and custom labels.
export function workspaceLayout(root) {
  const file = process.env.CODE_GPUI_WORKSPACE_FILE;
  const source = process.env.CODE_GPUI_WORKSPACE_FOLDERS;
  const entries = source ? JSON.parse(source) : [{ path: root, name: basename(root) || root }];
  if ((file && !isAbsolute(file)) || !Array.isArray(entries) || !entries.length) {
    throw new Error('Invalid workspace layout');
  }
  const paths = new Set();
  const folders = entries.map(({ name, path }, index) => {
    const absolute = typeof path === 'string' && isAbsolute(path) && resolve(path);
    if (!absolute || typeof name !== 'string' || !name.trim()
      || (index === 0 && absolute !== root) || paths.has(absolute)) {
      throw new Error('Invalid workspace folder at index ' + index);
    }
    paths.add(absolute);
    return { uri: URI.file(absolute), name, index };
  });
  return {
    name: file ? basename(file, '.code-workspace') : folders[0].name,
    configuration: file ? URI.file(file) : null,
    folders,
  };
}

export function isWithin(base, path) {
  const rel = relative(base, path);
  return rel !== '..' && !rel.startsWith('..' + sep) && !isAbsolute(rel);
}

// As with getWorkspaceFolder, a nested workspace folder takes precedence.
export function containingFolder(folders, path) {
  let match;
  for (const folder of folders) {
    if (!isWithin(folder.uri.fsPath, path)) continue;
    if (!match || folder.uri.fsPath.length > match.uri.fsPath.length) match = folder;
  }
  return match;
}

export function namedFolder(workspace, name) {
  const matches = workspace.folders.filter(folder => folder.name === name);
  if (matches.length !== 1) throw new Error((matches.length ? 'Ambiguous' : 'Unknown') + ' workspace folder: ' + name);
  return matches[0].uri.fsPath;
}
