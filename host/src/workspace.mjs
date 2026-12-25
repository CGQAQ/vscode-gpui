import nodePath, { basename, isAbsolute, resolve } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { isAddress, provides } from './remote/authorities.mjs';

// Rust resolves workspace-file entries before launching the host. Treat the
// launch snapshot as authoritative, including the order and custom labels.
export function workspaceLayout(root) {
  const file = process.env.CODE_GPUI_WORKSPACE_FILE;
  const source = process.env.CODE_GPUI_WORKSPACE_FOLDERS;
  const entries = source ? JSON.parse(source) : [{ path: root, name: basename(root) || root }];
  const folders = workspaceFolders(entries);
  if ((file && !isAbsolute(file)) || (folders.length && folders[0].uri.fsPath !== root)) throw new Error('Invalid workspace layout');
  return {
    name: file ? basename(file, '.code-workspace') : folders[0]?.name ?? '',
    configuration: file ? URI.file(file) : null,
    folders,
    start: URI.file(root),
  };
}

// Extensions see no workspace at all in a window that shows no folder.
export const hasWorkspace = workspace => !!(workspace.configuration || workspace.folders.length);

export function sharedWorkspace(workspace) {
  if (!hasWorkspace(workspace)) return null;
  const { start: _, ...data } = workspace;
  return data;
}

// Terminals and tasks start here. Without a folder that is only a place to
// begin from, which must never be listed, watched or searched.
export const firstFolder = workspace => workspace.folders[0]?.uri ?? workspace.start;

/**
 * The workspace with folders that extensions provide. Only extensions and
 * what follows them see it. Whatever works with the disk keeps the one
 * without folders, because it would look for them on this computer.
 */
export function providedWorkspace(workspace, folders) {
  provides(folders.map(({ uri }) => uri));
  const all = workspaceFolders(folders.map(({ uri, name }) => ({ path: uri, name })));
  return { ...workspace, name: workspace.configuration ? workspace.name : all[0]?.name ?? '', folders: all };
}

export function workspaceFolders(entries) {
  if (!Array.isArray(entries)) throw new Error('Invalid workspace layout');
  const paths = new Set();
  return entries.map(({ name, path }, index) => {
    const address = typeof path === 'string' && isAddress(path) && path;
    const absolute = address || typeof path === 'string' && isAbsolute(path) && resolve(path);
    if (!absolute || typeof name !== 'string' || !name.trim()
      || paths.has(absolute)) {
      throw new Error('Invalid workspace folder at index ' + index);
    }
    paths.add(absolute);
    return { uri: address ? URI.parse(address, true) : URI.file(absolute), name, index };
  });
}

export function isWithin(base, path, { relative, sep, isAbsolute } = nodePath) {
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

export function namedFolder(workspace, name, pathOf = uri => uri.fsPath) {
  const matches = workspace.folders.filter(folder => folder.name === name);
  if (matches.length !== 1) throw new Error((matches.length ? 'Ambiguous' : 'Unknown') + ' workspace folder: ' + name);
  return pathOf(matches[0].uri);
}
