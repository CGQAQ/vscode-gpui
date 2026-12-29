import nodePath, { basename, isAbsolute, resolve } from 'node:path';
import { isEqualOrParent } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { isAddress, provides } from './remote/authorities.mjs';
import { say } from './words.mjs';

// Rust resolves workspace-file entries before launching the host. Treat the
// launch snapshot as authoritative, including the order and custom labels.
export function workspaceLayout(root) {
  const file = process.env.CODE_GPUI_WORKSPACE_FILE;
  const source = process.env.CODE_GPUI_WORKSPACE_FOLDERS;
  const entries = source ? JSON.parse(source) : [{ path: root, name: basename(root) || root }];
  provides(addressesOf(entries));
  const all = workspaceFolders(entries), folders = all.filter(isOnDisk);
  if ((file && !isAbsolute(file)) || (all.length && folders[0]?.uri.fsPath !== root)) throw new Error('Invalid workspace layout');
  return {
    name: workspaceName(file, all),
    configuration: file ? URI.file(file) : null,
    folders, all,
    start: URI.file(root),
  };
}

export const isOnDisk = ({ uri }) => uri.scheme === 'file';

/** Those of the entries that an extension provides. */
export const addressesOf = entries => entries.map(({ path }) => path).filter(path => typeof path === 'string' && !isAbsolute(path) && !path.startsWith('vscode-remote:'));

/**
 * All folders of a workspace. The one for whatever works with the disk has
 * those of extensions only here, and each folder keeps its number in this list.
 */
export const allFolders = workspace => workspace.all ?? workspace.folders;

/** Whether folders have settings of their own beside those of the workspace. */
export const isMulti = workspace => !!workspace.configuration || allFolders(workspace).length > 1;

/** What extensions read as the name. Several folders without a file have none of their own. */
export const workspaceName = (file, folders) => file || folders.length > 1
  ? say`${file ? basename(file, '.code-workspace') : 'Untitled'} (Workspace)` : folders[0]?.name ?? '';

const unnamed = /[\\/]Workspaces[\\/][\da-f]{16}[\\/]Untitled\.code-workspace$/i;

// Extensions see no workspace at all in a window that shows no folder.
export const hasWorkspace = workspace => !!(workspace.configuration || workspace.folders.length);

/** What extensions see. `suffixOf` tells what their name of a workspace says about its place. */
export function sharedWorkspace(workspace, suffixOf) {
  if (!hasWorkspace(workspace)) return null;
  const { start: _, all: __, ...data } = workspace, { configuration, folders } = workspace;
  const place = configuration ?? (folders.length === 1 ? folders[0].uri : undefined), suffix = place && suffixOf(place);
  return { ...data, name: suffix ? `${data.name} [${suffix}]` : data.name, isUntitled: unnamed.test(workspace.configuration?.fsPath) };
}

// Terminals and tasks start here. Without a folder that is only a place to
// begin from, which must never be listed, watched or searched.
export const firstFolder = workspace => workspace.folders[0]?.uri ?? workspace.start;

/**
 * The workspace with folders that extensions provide. Only extensions and
 * what follows them see it. Whatever works with the disk keeps the one
 * without them, because it would look for them on this computer.
 */
export function providedWorkspace(workspace, folders) {
  provides(folders.map(({ uri }) => uri), true);
  const all = workspaceFolders(folders.map(({ uri, name }) => ({ path: uri, name })));
  return { ...workspace, name: workspaceName(workspace.configuration?.fsPath, all), folders: all, all: undefined };
}

/** The same for a window with folders on this computer. */
export const wholeWorkspace = workspace => ({ ...workspace, folders: workspace.all, all: undefined });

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

// As with getWorkspaceFolder, a nested workspace folder takes precedence. A
// file that isn't on this computer has an address instead of a path.
export function containingFolder(folders, path) {
  const uri = isAddress(path) ? URI.parse(path, true) : undefined;
  let match;
  for (const folder of folders) {
    if (uri ? !isEqualOrParent(uri, folder.uri) : folder.uri.scheme !== 'file' || !isWithin(folder.uri.fsPath, path)) continue;
    if (!match || folder.uri.fsPath.length > match.uri.fsPath.length) match = folder;
  }
  return match;
}

export function namedFolder(workspace, name, pathOf = uri => uri.fsPath) {
  const matches = workspace.folders.filter(folder => folder.name === name);
  if (matches.length !== 1) throw new Error((matches.length ? 'Ambiguous' : 'Unknown') + ' workspace folder: ' + name);
  return pathOf(matches[0].uri);
}
