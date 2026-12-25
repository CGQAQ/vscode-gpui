// The window decides whether its workspace is trusted. Any additional
// resource approvals here apply only to this host session.
import { lstat, realpath, stat } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { isThere } from './remote/authorities.mjs';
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

/** VS Code trusts what extensions provide, apart from what comes from the net. */
const isVouched = uri => isThere(uri) && !['http', 'https', 'vscode-remote', 'vscode-vfs'].includes(uri.scheme);

export async function workspaceTrust({ workspace, ext, modalMessage, mode, ask }) {
  const grants = new Map();
  let roots = new Map(), file;
  async function rebind(folders) {
    const next = new Map();
    for (const { uri } of folders) {
      // Never silently trust a replacement at an unchanged root path.
      next.set(uri.fsPath, roots.has(uri.fsPath) ? roots.get(uri.fsPath) : await identify(uri));
    }
    // Saving the workspace atomically can replace the workspace file itself.
    file = workspace.configuration && await identify(workspace.configuration);
    const changed = next.size !== roots.size || [...next.keys()].some(path => !roots.has(path));
    roots = next;
    return changed;
  }
  await rebind(workspace.folders);
  const holds = item => [...roots.values(), file].some(root => root && (root.path === item.path || isWithin(root.path, item.path)));
  async function trusted(item) {
    // Nothing else can vouch for a workspace that is not trusted itself.
    if (!item || !mode.trusted && holds(item)) return false;
    const snapshot = roots;
    for (const grant of [...mode.trusted ? [...snapshot.values(), file] : [], ...grants.values()]) {
      if (!grant?.identity) continue;
      if (grant.path !== item.path && !(grant.directory && isWithin(grant.path, item.path))) continue;
      const current = await identify(URI.file(grant.path));
      if (snapshot !== roots) return false;
      if (current?.path === grant.path && current.identity === grant.identity) return true;
    }
    return false;
  }

  /** Whether the workspace is still the one that the user trusts. */
  async function current() {
    if (!mode.trusted) return false;
    // The workbench already prompted before launch. Never extend its
    // original approval to a workspace folder replaced during this session.
    const snapshot = roots;
    for (const path of snapshot.keys()) if (!await trusted(await identify(URI.file(path)))) return false;
    return snapshot === roots;
  }

  const service = {
    async $requestWorkspaceTrust() {
      if (mode.trusted) return current();
      if (mode.granted) return true;
      // The extensions start again if the user says yes, so nobody waits for the answer.
      ask();
      return undefined;
    },
    async $isResourceTrusted(resource) {
      if (isVouched(URI.revive(resource))) return true;
      return trusted(await identify(resource));
    },
    async $requestResourceTrust({ uri, message }) {
      if (isVouched(URI.revive(uri))) return true;
      const item = await identify(uri);
      if (await trusted(item)) return true;
      if (!item?.identity) return false;
      if (!mode.trusted && holds(item)) return service.$requestWorkspaceTrust();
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
  return { service, rebind, current };
}
