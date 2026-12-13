// The pinned consumer uses its in-process providers for most workspace.fs
// calls. These methods also handle the very first request for a lazy scheme,
// before its provider exists in the extension host.
import { lstat } from 'node:fs/promises';
import { writeProviderFile } from './provider-files.mjs';
import { extUri, extUriIgnorePathCase } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import {
  FilePermission, FileType, FileSystemProviderCapabilities as Caps,
  FileSystemProviderErrorCode as Code, toFileSystemProviderErrorCode,
} from 'vs/platform/files/common/files.js';

function fail(name, resource) {
  throw Object.assign(new Error(resource.toString(true)), { name });
}

function resourceUri(value) {
  const uri = URI.revive(value);
  if (!extUri.isAbsolutePath(uri) || uri.path.split('/').some(part => part === '.' || part === '..')) {
    fail(Code.NoPermissions, uri);
  }
  return uri;
}

// ExtHostConsumerFileSystem reconstructs a typed vscode.FileSystemError
// from the *name* of an RPC failure, including errors returned by providers.
const rpc = fn => async (resource, ...args) => {
  try {
    return await fn(resourceUri(resource), ...args);
  } catch (error) {
    const code = toFileSystemProviderErrorCode(error);
    if (code !== Code.Unknown) error.name = code;
    throw error;
  }
};

function writable(stat, uri) {
  if (stat?.permissions & (FilePermission.Readonly | FilePermission.Locked)) fail(Code.NoPermissions, uri);
}

// The built-in disk shortcut handles ordinary local reads, writes, mkdir
// and permanent deletion. The remaining disk operations must go through
// the workbench, including its confirmation and version/digest checks.
async function diskFile(uri, required) {
  if (uri.authority || uri.query || uri.fragment || uri.path.startsWith('//')) fail(Code.NoPermissions, uri);
  let stat;
  try {
    stat = await lstat(uri.fsPath);
  } catch (error) {
    if (error.code === 'ENOENT' && !required) return;
    if (error.code === 'ENOENT') fail(Code.FileNotFound, uri);
    if (error.code === 'ENOTDIR') fail(Code.FileNotADirectory, uri);
    fail(Code.NoPermissions, uri);
  }
  if (stat.isDirectory()) fail(Code.FileIsADirectory, uri);
  if (!stat.isFile()) fail(Code.NoPermissions, uri);
  return stat;
}

export function consumerFiles({ ext, activate, applyEdits, handleFor, capabilities }) {
  const api = ext.ExtHostFileSystem;
  async function provider(uri, write = false) {
    const { scheme } = uri;
    if (scheme.toLowerCase() === 'file') fail(Code.Unavailable, uri);
    if (handleFor(scheme) === undefined) await activate('onFileSystem:' + scheme);
    const handle = handleFor(scheme), caps = capabilities.get(handle);
    if (handle === undefined || !(caps & Caps.FileReadWrite)) fail(Code.Unavailable, uri);
    if (write && (caps & Caps.Readonly)) fail(Code.NoPermissions, uri);
    // Keep the handle across all awaits. A provider disposed during a
    // stat or directory creation must never redirect a pending write.
    const call = (method, ...args) => {
      if (handleFor(scheme) !== handle) fail(Code.Unavailable, uri);
      return api[method](handle, ...args);
    };
    const paths = caps & Caps.PathCaseSensitive ? extUri : extUriIgnorePathCase;
    async function existing(target) {
      try { return await call('$stat', target); }
      catch (error) {
        if (toFileSystemProviderErrorCode(error) !== Code.FileNotFound) throw error;
      }
    }
    async function mkdirp(folder, forChild = false) {
      const missing = [];
      while (!paths.isEqual(folder, paths.dirname(folder))) {
        const stat = await existing(folder);
        if (stat) {
          if (!(stat.type & FileType.Directory)) fail(Code.FileNotADirectory, folder);
          if (forChild || missing.length) writable(stat, folder);
          break;
        }
        missing.push(folder);
        folder = paths.dirname(folder);
      }
      for (const directory of missing.reverse()) {
        try { await call('$mkdir', directory); }
        catch (error) {
          if (toFileSystemProviderErrorCode(error) !== Code.FileExists) throw error;
          if (!((await call('$stat', directory)).type & FileType.Directory)) fail(Code.FileNotADirectory, directory);
        }
      }
    }
    return { call, caps, existing, paths, mkdirp };
  }

  async function transfer(copy, source, resource, options) {
    const target = resourceUri(resource), overwrite = options?.overwrite === true;
    if (source.scheme !== target.scheme || source.authority !== target.authority) fail(Code.NoPermissions, target);
    if (source.scheme === 'file') {
      await diskFile(source, true);
      if (source.toString() === target.toString()) return;
      if (await diskFile(target, false) && !overwrite) fail(Code.FileExists, target);
      if (!await applyEdits([{ oldResource: source, newResource: target, copy, options: { overwrite } }])) {
        fail(Code.NoPermissions, target);
      }
      return;
    }
    const { call, caps, existing, paths, mkdirp } = await provider(source, true);
    const stat = await call('$stat', source);
    if (source.toString() === target.toString()) return;
    if (!copy) writable(stat, source);
    const caseOnly = paths.isEqual(source, target);
    if (caseOnly && copy) fail(Code.FileExists, target);
    if (!caseOnly && (paths.isEqualOrParent(target, source) || paths.isEqualOrParent(source, target))) {
      fail(Code.NoPermissions, target);
    }
    const destination = await existing(target);
    if (destination && !caseOnly && !overwrite) fail(Code.FileExists, target);
    writable(destination, target);
    // Never pre-delete a destination. If this provider lacks a copy
    // implementation, a single file can still be copied as opaque bytes.
    if (copy && !(caps & Caps.FileFolderCopy)) {
      if (stat.type !== FileType.File || (destination && destination.type !== FileType.File)) fail(Code.Unavailable, target);
      const bytes = await call('$readFile', source);
      await mkdirp(paths.dirname(target), true);
      return call('$writeFile', target, bytes, { create: true, overwrite });
    }
    await mkdirp(paths.dirname(target), true);
    return call(copy ? '$copy' : '$rename', source, target, { overwrite });
  }

  return {
    $stat: rpc(async uri => (await provider(uri)).call('$stat', uri)),
    $readdir: rpc(async uri => {
      const { call } = await provider(uri);
      if (!((await call('$stat', uri)).type & FileType.Directory)) fail(Code.FileNotADirectory, uri);
      return call('$readdir', uri);
    }),
    $readFile: rpc(async uri => (await provider(uri)).call('$readFile', uri)),
    $writeFile: rpc(async (uri, bytes) => {
      const { call, caps, existing, paths, mkdirp } = await provider(uri, true);
      const stat = await existing(uri);
      if (stat?.type & FileType.Directory) fail(Code.FileIsADirectory, uri);
      writable(stat, uri);
      await mkdirp(paths.dirname(uri), true);
      return writeProviderFile(call, caps, uri, stat, bytes);
    }),
    $rename: rpc((...args) => transfer(false, ...args)),
    $copy: rpc((...args) => transfer(true, ...args)),
    $mkdir: rpc(async uri => (await provider(uri, true)).mkdirp(uri)),
    $delete: rpc(async (uri, options) => {
      if (options?.atomic) fail(Code.Unavailable, uri);
      if (uri.scheme === 'file') {
        await diskFile(uri, true);
        if (!await applyEdits([{ oldResource: uri }])) fail(Code.NoPermissions, uri);
        return;
      }
      const { call, caps } = await provider(uri, true);
      const useTrash = !!options?.useTrash, recursive = options?.recursive === true;
      if (useTrash && !(caps & Caps.Trash)) fail(Code.Unavailable, uri);
      const stat = await call('$stat', uri);
      writable(stat, uri);
      if (!recursive && (stat.type & FileType.Directory) && (await call('$readdir', uri)).length) fail(Code.NoPermissions, uri);
      return call('$delete', uri, { recursive, useTrash, atomic: false });
    }),
  };
}
