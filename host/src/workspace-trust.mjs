// Native Restricted Mode controls the lifetime of the extension host. Any
// additional resource approvals here apply only to this host session.
import { lstat, realpath, stat } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { isWithin } from './workspace.mjs';

const invalidPath = /[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/;

async function identify(resource) {
  const uri = URI.revive(resource);
  if (uri?.scheme !== 'file' || uri.authority || !isAbsolute(uri.fsPath) ||
      /^[/\\]{2}/.test(uri.fsPath) || invalidPath.test(uri.fsPath) ||
      uri.path.split('/').includes('..')) return;
  let path = uri.fsPath;
  const missing = [];
  for (;;) {
    try {
      await lstat(path);
      break;
    } catch (error) {
      if (error.code !== 'ENOENT' || dirname(path) === path) return;
      missing.push(basename(path));
      path = dirname(path);
    }
  }
  // Never treat a broken link as a missing child of its parent.
  try {
    const canonical = await realpath(path);
    if (invalidPath.test(canonical)) return;
    const info = await stat(canonical, { bigint: true });
    if (missing.length) {
      if (!info.isDirectory()) return;
      return { path: join(canonical, ...missing.reverse()) };
    }
    if (!info.isFile() && !info.isDirectory()) return;
    return { path: canonical, directory: info.isDirectory(), identity: info.dev + ':' + info.ino };
  } catch { return undefined; }
}

export async function workspaceTrust({ workspace, ext, modalMessage }) {
  const roots = workspace.folders.map(folder => folder.uri);
  const grants = new Map();
  for (const uri of [...roots, workspace.configuration].filter(Boolean)) {
    const item = await identify(uri);
    if (item?.identity) grants.set(item.path, item);
  }
  async function trusted(item) {
    if (!item) return false;
    for (const grant of grants.values()) {
      if (grant.path !== item.path && !(grant.directory && isWithin(grant.path, item.path))) continue;
      const current = await identify(URI.file(grant.path));
      if (current?.path === grant.path && current.identity === grant.identity) return true;
    }
    return false;
  }

  return {
    async $requestWorkspaceTrust() {
      // The workbench already prompted before launch. Never extend its
      // original approval to a workspace folder replaced during this session.
      for (const uri of roots) if (!await trusted(await identify(uri))) return false;
      return true;
    },
    async $isResourceTrusted(resource) {
      return trusted(await identify(resource));
    },
    async $requestResourceTrust({ uri, message }) {
      const item = await identify(uri);
      if (await trusted(item)) return true;
      if (!item?.identity) return false;
      const reason = typeof message === 'string' && message.trim()
        ? '\n\nExtension message\n' + message.trim().slice(0, 500) : '';
      const reply = await modalMessage('warn',
        item.directory ? 'Trust this folder and its contents for this session?' : 'Trust this file for this session?',
        item.path + reason, [{ handle: 1, title: 'Do Not Trust' }, { handle: 0, title: 'Trust for This Session' }]);
      if (reply !== 0) return reply === 1 ? false : undefined;
      const current = await identify(uri);
      if (current?.path !== item.path || current.identity !== item.identity) return false;
      grants.set(item.path, item);
      await ext.ExtHostWorkspace.$onDidChangeWorkspaceTrustedFolders();
      return true;
    },
  };
}
