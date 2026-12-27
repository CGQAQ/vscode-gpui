// What a snippet can say about its file and the workspace around it. Both can
// be on another computer or in the folder of an extension, whose paths are
// written as they are there.
import { posix } from 'node:path';
import { dirname, relativePath } from 'vs/base/common/resources.js';
import { parse as parseCell } from 'vs/workbench/services/notebook/common/notebookDocumentService.js';
import { keyOf, resourceOf } from './texts.mjs';
import { containingFolder } from './workspace.mjs';

/** A path as its own computer has it. `label` knows how an extension wants to show those of its folders. */
export function written(uri, label) {
  if (uri.scheme === 'file') return uri.fsPath;
  return (uri.scheme !== 'vscode-remote' && label?.(uri)) || (/^\/[a-z]:/i.test(uri.path) ? uri.path.slice(1).replaceAll('/', '\\') : uri.path);
}

/** The variables for the text with this key. A cell is a part of its notebook. */
export function fileVariables(key, folders = [], label) {
  if (!key) return {};
  const uri = parseCell(resourceOf(key))?.notebook ?? resourceOf(key), path = written(uri, label);
  // Every path here has its slashes, whatever its label looks like.
  const name = posix.basename(uri.path), parent = posix.dirname(uri.path), isBare = parent === '.';
  const folder = containingFolder(folders, keyOf(uri)), inside = folder && relativePath(folder.uri, uri);
  const usesBackslash = path.includes('\\') && !uri.path.includes('\\');
  return {
    TM_FILENAME: name,
    TM_FILENAME_BASE: posix.parse(name).name,
    TM_FILEPATH: path,
    TM_DIRECTORY: isBare ? '' : written(dirname(uri), label),
    TM_DIRECTORY_BASE: isBare ? '' : posix.basename(parent),
    RELATIVE_FILEPATH: inside === undefined ? path : usesBackslash ? inside.replaceAll('/', '\\') : inside,
  };
}

/** The same for the workspace, if it isn't on this computer. */
export function workspaceVariables({ configuration, folders }, label) {
  const place = configuration ?? (folders.length === 1 ? folders[0].uri : undefined);
  if (!place || place.scheme === 'file') return;
  return {
    WORKSPACE_NAME: posix.basename(place.path, configuration ? '.code-workspace' : ''),
    WORKSPACE_FOLDER: written(configuration ? dirname(place) : place, label),
  };
}
