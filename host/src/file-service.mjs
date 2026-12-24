// All files behind one service, as in VS Code: those on the disk, and those
// in file systems that extensions provide.
import { AsyncLocalStorage } from 'node:async_hooks';
import { FileService } from 'vs/platform/files/common/fileService.js';
import { DiskFileSystemProvider } from 'vs/platform/files/node/diskFileSystemProvider.js';
import {
  createFileSystemProviderError, FileSystemProviderCapabilities as Caps, FileSystemProviderErrorCode as Code,
} from 'vs/platform/files/common/files.js';
import { NullLogService } from 'vs/platform/log/common/log.js';
import { MainThreadFileSystem } from 'vs/workbench/api/browser/mainThreadFileSystem.js';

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

// What one edit does to files is one step in the window. The number says which edit it is.
export const whole = new AsyncLocalStorage();
let edits = 0;
export const asOneStep = run => whole.run(++edits, run);

export function createFileService({ ext, activate, request, trusted }) {
  const log = new NullLogService(), files = new Files(log);
  const lasting = new Set();
  let settled = Promise.resolve(), follow;

  async function ask(event) {
    if (!await trusted()) throw createFileSystemProviderError('Restricted Mode', Code.NoPermissions);
    const { ok, value } = await request({ ...event, group: whole.getStore() });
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
  files.onWillActivateFileSystemProvider(event => {
    if (!files.hasProvider({ scheme: event.scheme })) event.join(activate('onFileSystem:' + event.scheme));
  });
  files.onDidRunOperation(event => {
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
  for (const name of ['$stat', '$readdir', '$readFile', '$ensureActivation', '$registerFileSystemProvider', '$unregisterProvider']) {
    service[name] = main[name].bind(main);
  }
  for (const name of ['$writeFile', '$rename', '$copy', '$mkdir', '$delete']) service[name] = followed(name);

  return {
    files, service,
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
