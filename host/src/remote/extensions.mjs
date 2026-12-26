// Extensions of the other computer, and its files for the extensions here.
// This process has a connection of its own for them, beside the one of the
// window, and both end with it.
import { URI } from 'vs/base/common/uri.js';
import { sharedWorkspace } from '../workspace.mjs';
import { connect, quietLog } from './connection.mjs';
import { farSettings } from './settings.mjs';

/** Sends extension hosts the folder over there. The parts of the workbench here don't know it, because they would look for it on this computer. */
export function withFolder(workspace, folder) {
  if (!folder) return sharedWorkspace(workspace);
  const uri = URI.parse(folder.uri, true);
  return { id: workspace.id, name: folder.name, configuration: null, folders: [{ uri, name: folder.name, index: 0 }] };
}

/** Over there each extension is where its server has it, and not where its copy is. */
export function original(extensions, far) {
  return extensions.map(extension => {
    const known = far.get(extension.identifier.value.toLowerCase());
    return known ? { ...extension, extensionLocation: URI.parse(known.location, true), isBuiltin: known.builtin } : extension;
  });
}

/** What VS Code's client has to tell about its connections. */
export const createLogger = (authority, log) => quietLog((level, text) => { if (level !== 'info') log(`[${authority}] ${text}`); });

export function createThere({ authority, place, logger, hosts, docs, settings, folder, git, report, reached }) {
  let joined;

  async function join({ version, commit }) {
    const connection = await connect(place, { authority, commit, log: logger });
    docs.reach(connection.files);
    // The extensions over there ask for settings as soon as they start.
    await settings.reach(farSettings({ files: docs.files, machine: connection.environment.settingsPath, shares: connection.environment.useHostProxy, folder: folder && URI.parse(folder.uri, true) }));
    if (version) {
      const server = { version, commit, environment: connection.environment };
      hosts.connect({ ...server, extension: await git.bring(connection) });
      reached(server);
    } else {
      hosts.leaveThere();
      git.refuse();
    }
    return connection;
  }

  return {
    /** The window has reached the computer. Without a `version`, the server is another one, and runs nothing for us. */
    join(server) {
      joined ??= join(server);
      return joined.catch(error => {
        joined = undefined;
        report(error);
      });
    },
    async shutdown() { (await joined?.catch(() => {}))?.end(); },
  };
}
