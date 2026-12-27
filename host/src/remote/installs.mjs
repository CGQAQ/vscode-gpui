// Installs extensions on the other computer and removes them there. The server
// does so itself, and only gets the file. VS Code lets the server ask for it,
// but it asks the first window that is connected, and that can be another app.
import { randomUUID } from 'node:crypto';
import { open } from 'node:fs/promises';
import { URI } from 'vs/base/common/uri.js';
import { ExtensionType } from 'vs/platform/extensions/common/extensions.js';
import { isBoth, sideOf } from './choice.mjs';

const PART = 1024 * 1024;

export function createInstalls({ environment, manage, files, log }) {
  const at = path => environment.userHome.with({ path });
  /** Large packages go in parts, so that other messages come through between them. */
  async function upload(path, uri) {
    const from = await open(path);
    try {
      const to = await files.open(uri, { create: true });
      try {
        const buffer = Buffer.alloc(PART);
        for (let at = 0; ;) {
          const { bytesRead } = await from.read(buffer, 0, PART, at);
          if (!bytesRead) break;
          for (let done = 0; done < bytesRead;) done += await files.write(to, at + done, buffer, done, bytesRead - done);
          at += bytesRead;
        }
      } finally { await files.close(to); }
    } finally { await from.close(); }
  }

  return {
    /** The system there, as registries name it, and on which sides these manifests belong. */
    async sides({ manifests, kinds }) {
      const wishes = new Map(Object.entries(kinds ?? {}).map(([id, kind]) => [id.toLowerCase(), kind]));
      const side = manifest => isBoth(manifest) ? 'both' : sideOf(manifest, wishes.get(`${manifest.publisher}.${manifest.name}`.toLowerCase()));
      return { value: { target: await manage.call('getTargetPlatform'), sides: manifests.map(side) } };
    },
    /** `vsix` is a file here. `exact` keeps this version until the user updates it. */
    async install({ vsix, exact = false }) {
      // The server has a folder for such files.
      const folder = URI.joinPath(environment.settingsPath, '../../CachedExtensionVSIXs'), uri = URI.joinPath(folder, randomUUID());
      await files.stat(folder).catch(() => files.mkdir(folder));
      try {
        await upload(vsix, uri);
        const { identifier, manifest } = await manage.call('install', [uri, { donotIncludePackAndDependencies: true, installGivenVersion: exact }]);
        return { value: { id: identifier.id, version: manifest.version } };
      } finally {
        await files.delete(uri, { recursive: false, useTrash: false, atomic: false }).catch(error => log(`A file stays on the other computer: ${uri.path}. ${error.message}`));
      }
    },
    /** An extension in a folder there. It stays in that folder, and the server only remembers the place. */
    async load({ path }) {
      await files.stat(at(path + '/package.json')).catch(() => { throw new Error('This folder has no extension.'); });
      const profile = environment.profiles?.all.find(({ isDefault }) => isDefault)?.extensionsResource;
      if (!profile) throw new Error('This server can not do that.');
      const { identifier, manifest } = await manage.call('installFromLocation', [at(path), profile]);
      return { value: { id: identifier.id, version: manifest.version } };
    },
    async uninstall({ extension: id }) {
      const all = await manage.call('getInstalled', [ExtensionType.User]);
      const found = all.find(({ identifier }) => identifier.id.toLowerCase() === id.toLowerCase());
      if (!found) throw new Error(`${id} is not installed there.`);
      await manage.call('uninstall', [found, {}]);
      return {};
    },
  };
}
