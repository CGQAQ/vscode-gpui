// Extensions of the other computer, and its files for the extensions here.
// This process has a connection of its own for them, beside the one of the
// window, and both end with it.
import { URI } from 'vs/base/common/uri.js';
import { connect, quietLog } from './connection.mjs';
import { farSettings, ownSettings } from './settings.mjs';

/** Over there each extension is where its server has it, and not where its copy is. */
export function original(extensions, far) {
  return extensions.map(extension => {
    const known = far.get(extension.identifier.value.toLowerCase());
    return known ? { ...extension, extensionLocation: URI.parse(known.location, true), isBuiltin: known.builtin } : extension;
  });
}

/** What VS Code's client has to tell about its connections. */
export const createLogger = (authority, log) => quietLog((level, text) => { if (level !== 'info') log(`[${authority}] ${text}`); });

/** `workspace` has the folders over there, whose settings count once the user has `granted` trust. */
export function createThere({ authority, place, logger, hosts, docs, settings, workspace, granted, git, report, reached }) {
  let joined, environment;

  /** The folders can be other ones after a while, and the user can trust them later. */
  async function follow() {
    if (!environment) return;
    const { settingsPath: machine, useHostProxy: shares } = environment;
    await settings.reach(farSettings({ files: docs.files, machine, shares, ...granted() ? ownSettings(workspace) : {} }));
  }

  async function join({ version, commit }) {
    const connection = await connect(place, { authority, commit, log: logger });
    docs.reach(connection.files);
    // The extensions over there ask for settings as soon as they start.
    environment = connection.environment;
    await follow();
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
    follow,
    /** The folder of the user over there, once it is known. */
    home: () => environment?.userHome,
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
