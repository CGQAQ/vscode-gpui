// All files behind one service, as in VS Code: those on the disk, and those
// in file systems that extensions provide.
import { FileService } from 'vs/platform/files/common/fileService.js';
import { DiskFileSystemProvider } from 'vs/platform/files/node/diskFileSystemProvider.js';
import {
  createFileSystemProviderError, FileOperation, FileSystemProviderCapabilities as Caps, FileSystemProviderErrorCode as Code,
} from 'vs/platform/files/common/files.js';
import { NullLogService } from 'vs/platform/log/common/log.js';
import { MainThreadFileSystem } from 'vs/workbench/api/browser/mainThreadFileSystem.js';
import { wholeEdit } from './whole-edits.mjs';
import { isThere, ownAuthority } from './remote/authorities.mjs';

// VS Code deletes what is in the way before a file takes its place. If an
// extension fails to put the file there, the old one comes back.
class Files extends FileService {
  copy(from, to, overwrite, ...rest) { return this.replace(to, overwrite, () => super.copy(from, to, overwrite, ...rest)); }
  move(from, to, overwrite, ...rest) { return this.replace(to, overwrite, () => super.move(from, to, overwrite, ...rest)); }
  async replace(uri, overwrite, run) {
    const old = overwrite && uri.scheme !== 'file' ? await this.readFile(uri).catch(() => undefined) : undefined;
    try {
      return await run();
    } catch (error) {
      if (old && !await this.exists(uri)) await this.writeFile(uri, old.value).catch(() => {});
      throw error;
    }
  }
}

export function createFileService({ ext, activate, request, trusted, moved = () => {} }) {
  const log = new NullLogService(), files = new Files(log);
  const lasting = new Set();
  let settled = Promise.resolve(), follow;

  async function ask(event) {
    if (!await trusted()) throw createFileSystemProviderError('Restricted Mode', Code.NoPermissions);
    const { ok, value } = await request({ ...event, group: wholeEdit() });
    if (!ok) throw createFileSystemProviderError(String(value ?? 'The file was left as it is'), Code.NoPermissions);
    return value;
  }

  // The window moves and deletes files. Its editors, the local history and
  // undo go along, and it asks before something would be lost.
  class Disk extends DiskFileSystemProvider {
    get capabilities() { return super.capabilities | Caps.Trash; }
    async rename(from, to) {
      await this.stat(from);
      const moved = await ask({ type: 'moveFile', path: from.fsPath, newPath: to.fsPath });
      if (moved?.elsewhere) {
        // Another drive.
        await this.copy(from, to, { overwrite: false });
        await this.delete(from);
      }
    }
    async delete(uri) {
      await this.stat(uri);
      await ask({ type: 'discardFile', path: uri.fsPath, trash: !lasting.has(uri.toString()) });
    }
  }
  files.registerProvider('file', new Disk(log));
  // Whoever asks for files of another computer waits for the connection.
  const reached = Promise.withResolvers();
  files.onWillActivateFileSystemProvider(event => {
    if (event.scheme === 'vscode-remote' && ownAuthority() !== undefined) event.join(reached.promise);
    else if (!files.hasProvider({ scheme: event.scheme })) event.join(activate('onFileSystem:' + event.scheme));
  });
  files.onDidRunOperation(event => {
    if (event.isOperation(FileOperation.MOVE) && isThere(event.resource)) moved(event.resource, event.target.resource);
    settled = settled.then(() => follow?.(event)).catch(error => console.error(error));
  });

  const main = new MainThreadFileSystem({ getProxy: id => ext[id.sid] }, files);
  /** Open documents have followed once this ends. */
  const followed = name => async (...args) => {
    const result = await main[name](...args);
    await settled;
    return result;
  };
  const service = {};
  for (const name of ['$stat', '$readdir', '$readFile', '$ensureActivation', '$registerFileSystemProvider', '$unregisterProvider', '$onFileSystemChange']) {
    service[name] = (...args) => main[name](...args);
  }
  for (const name of ['$writeFile', '$rename', '$copy', '$mkdir', '$delete']) service[name] = followed(name);

  return {
    files, service,
    /** The hosts miss what comes before they start. */
    announce() {
      for (const { scheme, capabilities } of files.listCapabilities()) {
        void ext.ExtHostFileSystemInfo.$acceptProviderInfos({ scheme, path: '/' }, capabilities);
      }
    },
    /** The files of the other computer are there. */
    reach(provider) {
      files.registerProvider('vscode-remote', provider);
      reached.resolve();
    },
    /** Gets what happened to each file, one after the other. */
    onDidRun(callback) { follow = callback; },
    settled: () => settled,
    /** Deletes without the Recycle Bin. */
    async deleteForGood(uri, options) {
      const key = uri.toString();
      lasting.add(key);
      try { await files.del(uri, { ...options, useTrash: false }); } finally { lasting.delete(key); }
    },
  };
}
