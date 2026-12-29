import { dirname, posix } from 'node:path';
import { say } from './words.mjs';

// An extension can provide a folder. Its path alone says nothing then.
const isLocal = uri => !uri.scheme || uri.scheme === 'file';
const keyOf = uri => isLocal(uri) ? uri.fsPath : uri.toString();
const around = uri => isLocal(uri) ? dirname(uri.fsPath) : uri.with({ path: posix.dirname(uri.path) }).toString(true);

export async function pickWorkspaceFolder(workspace, request, options) {
  if (!workspace?.folders?.length) return;
  // Keep the handle-to-path mapping fixed while the picker is open. Workspace
  // labels can repeat and a different folder can move into the same index.
  const paths = workspace.folders.map(folder => keyOf(folder.uri));
  const labels = new Set();
  const repeated = new Set();
  for (const { name } of workspace.folders) {
    if (labels.has(name)) repeated.add(name);
    labels.add(name);
  }
  const items = workspace.folders.map(({ name, uri }, handle) => ({
    handle, label: name, description: repeated.has(name) ? paths[handle] : around(uri),
  }));
  const placeholder = typeof options?.placeHolder === 'string' ? options.placeHolder : undefined;
  const { ok, value } = await request({
    type: 'pick', items, placeholder: placeholder || say('Select workspace folder'),
    options: { active: 0, matchDescription: true, ignoreFocusOut: options?.ignoreFocusOut === true },
  });
  if (!ok || !Number.isSafeInteger(value) || value < 0 || value >= paths.length) return;
  // ExtHostQuickOpen uses this URI to return the extension's own WorkspaceFolder.
  return workspace.folders?.find(folder => keyOf(folder.uri) === paths[value]);
}
