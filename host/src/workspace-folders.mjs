import { isAbsolute } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { basenameOrAuthority } from 'vs/base/common/resources.js';
import { isOwn, provides } from './remote/authorities.mjs';
import { addressesOf, hasWorkspace, isOnDisk, workspaceFolders, workspaceName } from './workspace.mjs';

function addition({ uri, name }) {
  const value = URI.revive(uri);
  const isLocal = value?.scheme === 'file';
  // Another extension can provide a folder with any other scheme. A window has folders of one other computer at most.
  if (!(isLocal ? !value.authority && !value.query && !value.fragment && isAbsolute(value.fsPath) && !/^[/\\]{2}/.test(value.fsPath)
    : /^[a-z][\w+.-]+$/i.test(value?.scheme) && value.scheme !== 'untitled' && (value.scheme !== 'vscode-remote' || isOwn(value.authority)) && value.path.startsWith('/')) ||
      value.path.split('/').includes('..') || /[\x00-\x1f\x7f]/.test(value.path) ||
      (name !== undefined && (typeof name !== 'string' || !name.trim() || /[\x00-\x1f\x7f]/.test(name)))) {
    throw new Error('Expected a workspace folder of this computer or of an extension');
  }
  return { path: isLocal ? value.fsPath : value.with({ fragment: null }).toString(), name };
}

// Only a native snapshot commits a change. Native approval, persistence and
// trust checks must complete before any newly added root becomes accessible.
// `disk` is the same workspace with the folders of this computer alone.
export function createWorkspaceFolders({ workspace, disk, seen, ready, request, send, ext, trust, refresh }) {
  const api = ext.ExtHostWorkspace;
  let revision = 0, pending, changing = false, locationsRequested = false;
  async function locations(folders) {
    // Location names follow the URI even for custom .code-workspace labels.
    await Promise.all(folders.map(({ uri }) => api.$acceptWorkspaceFolderLocations([{
      folder: uri, locations: [{ uri, name: basenameOrAuthority(uri) }],
    }])));
  }

  return {
    service: {
      async $getWorkspaceFolderLocations() {
        if (locationsRequested) return;
        locationsRequested = true;
        // Early subscriptions precede $initializeWorkspace.
        await ready;
        await locations(workspace.folders);
      },
      async $updateWorkspaceFolders(extensionName, index, deleteCount, foldersToAdd) {
        if (pending || changing) throw new Error('Another workspace change is in progress');
        if (![index, deleteCount].every(value => Number.isSafeInteger(value) && value >= 0) ||
            index + deleteCount > workspace.folders.length || !Array.isArray(foldersToAdd) ||
            (!workspace.configuration && workspace.folders.length - deleteCount + foldersToAdd.length < 1)) {
          throw new Error('Invalid workspace folder edit');
        }
        const additions = foldersToAdd.map(addition);
        // The window takes the folders in, then starts its extensions again.
        if (!hasWorkspace(workspace)) return void send({ type: 'window', op: 'add', paths: additions.map(({ path }) => path) });
        const ticket = pending = { accepted: false };
        try {
          const result = await request({ type: 'workspaceFolders', extensionName, index, deleteCount, additions, revision });
          if (!result.ok || !ticket.accepted) throw new Error('Workspace folder change declined or superseded');
        } finally {
          if (pending === ticket) pending = undefined;
        }
      },
    },
    async accept(event) {
      if (!Number.isSafeInteger(event.revision) || event.revision <= revision) return;
      const addresses = addressesOf(event.folders);
      provides(addresses, addresses.length === event.folders.length);
      const folders = workspaceFolders(event.folders);
      if (!folders.length && !workspace.configuration) throw new Error('Invalid workspace layout');
      changing = true;
      try {
        const trustChanged = await trust.rebind(folders.filter(isOnDisk));
        // The workspace ID, configuration URI and array identity are shared
        // with storage, settings, editor services, trees and watchers.
        workspace.folders.splice(0, workspace.folders.length, ...folders);
        workspace.name = workspaceName(workspace.configuration?.path, folders);
        if (disk) {
          disk.folders.splice(0, disk.folders.length, ...folders.filter(isOnDisk));
          disk.name = workspace.name;
        }
        revision = event.revision;
        await refresh();
        // A change listener may synchronously initiate the next edit, even
        // before the workbench sends the result of the previous request.
        if (pending) pending.accepted = true;
        pending = undefined;
        changing = false;
        await api.$acceptWorkspaceData(seen(), 1);
        if (locationsRequested) await locations(folders);
        if (trustChanged) await api.$onDidChangeWorkspaceTrustedFolders();
      } finally {
        changing = false;
      }
    },
  };
}
